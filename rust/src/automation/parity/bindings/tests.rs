use super::*;
use uqm_engine::battle::{Battle, Cx, ElementId, ElementTable};
use uqm_engine::collections::observation::{Event, Sink};
use uqm_engine::graphics::drawable::FrameId;

fn observed_set(views: &[FrameId]) -> uqm_engine::battle::frames::Frames {
    use uqm_engine::battle::frames::{FrameArray, Frames, SharedFrames};
    Frames::shared(
        SharedFrames::Fixture(0),
        FrameArray::fixture_source(
            std::array::from_fn(|index| views[index.min(views.len() - 1)]),
            (),
            Some(views.as_ptr() as usize),
        ),
    )
}

fn observed_frame(raw: FrameId) -> uqm_engine::battle::frames::FrameSelection {
    uqm_engine::battle::frames::FrameArray::fixture([raw; 3], ())
        .view(0)
        .to_owned()
}

fn fields(journal: &mut Journal, elements: &ElementTable, id: ElementId) -> Fields {
    let key = id.slot_key();
    let element = &elements[id].state;
    let mut fields = Fields::new();
    for (name, image, frame) in [
        (
            "current.frame",
            ElementImage::CurrentFrame,
            element.current.image.frame.raw(),
        ),
        (
            "next.frame",
            ElementImage::NextFrame,
            element.next.image.frame.raw(),
        ),
    ] {
        journal.write_element_frame(key, image, frame.bits(), &mut fields, name);
    }
    for (name, image, array) in [
        (
            "current.farray",
            ElementImage::CurrentFrames,
            &element.current.image.frames,
        ),
        (
            "next.farray",
            ElementImage::NextFrames,
            &element.next.image.frames,
        ),
    ] {
        journal.write_element_frame_set(key, image, array.raw() as usize, &mut fields, name);
    }
    fields
}

fn drawable(trace: &Sink, owner: usize, frame: usize, index: u16) {
    trace.record(|| Event::Drawable(owner));
    trace.record(|| Event::Frame {
        address: frame,
        owner,
        index,
    });
}

fn frame_set(trace: &Sink, views: &[FrameId], role: &str) {
    trace.record(|| Event::FrameSet {
        address: views.as_ptr() as usize,
        frames: views.iter().map(|frame| frame.bits()).collect(),
        role: role.into(),
    });
}

/// A frame-array view edited in place, as `FrameArray::replace_view` reports it.
fn edit_view(trace: &Sink, views: &mut [FrameId], frame: FrameId) {
    trace.record(|| Event::ImageFrame {
        slot: views.as_ptr() as usize,
        address: frame.bits(),
        source_view: true,
    });
    views[0] = frame;
}

fn journal() -> (tempfile::TempDir, Journal) {
    let directory = crate::automation::parity_state::test_directory();
    let journal =
        Journal::create(directory.path()).unwrap_or_else(|error| panic!("journal: {error}"));
    (directory, journal)
}

/// A game that records into the journal's event log.
fn game(trace: &Sink) -> uqm_engine::Game {
    let mut game = uqm_engine::Game::new();
    game.kernel.install_trace(trace.clone());
    game.kernel.reset_element_capacity(2);
    game
}

#[test]
#[serial_test::serial]
fn hyperspace_swaps_refresh_the_live_global_view_and_restore_its_owner() {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let id = cx.alloc_element().unwrap();
    let mut stars = FrameId::from_bits(200 << 16);
    let mut ambient = FrameId::from_bits(400 << 16);
    drawable(&trace, 100, stars.bits(), 7);
    drawable(&trace, 300, ambient.bits(), 14);
    trace.observe_views(std::slice::from_ref(&stars), "engine-global:stars", |p| {
        p.bits()
    });
    cx.set_single_frames(
        id,
        observed_set(std::slice::from_ref(&stars)),
        observed_frame(stars),
    );
    journal.drain_events(&[]);
    let before = fields(&mut journal, cx.elements(), id);
    trace.swap_image_view(&mut ambient, &mut stars);
    journal.drain_events(&[]);
    let inside = fields(&mut journal, cx.elements(), id);
    assert_eq!(ambient.bits(), 200 << 16);
    assert_eq!(stars.bits(), 400 << 16);
    assert_eq!(inside["current.farray.0.index"], "14");
    assert_ne!(
        inside["current.farray.0.owner"],
        before["current.farray.0.owner"]
    );
    trace.swap_image_view(&mut ambient, &mut stars);
    journal.drain_events(&[]);
    assert_eq!(ambient.bits(), 400 << 16);
    assert_eq!(stars.bits(), 200 << 16);
    assert_eq!(fields(&mut journal, cx.elements(), id), before);
}

#[test]
#[serial_test::serial]
fn same_generation_rebind_and_stale_reference_have_different_provenance() {
    assert_eq!(rebind_history(false), rebind_history(true));
}

fn rebind_history(reuse: bool) -> Fields {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let id = cx.alloc_element().unwrap_or_else(|| panic!("element"));
    let pointer = FrameId::from_bits(200 << 16);
    let mut views = [pointer; 3];
    drawable(&trace, 100, pointer.bits(), 7);
    frame_set(&trace, &views, "old-set");
    cx.set_frame(id, false, observed_frame(pointer));
    cx.set_frames(id, false, observed_set(&views));
    journal.drain_events(&[]);
    let old = fields(&mut journal, cx.elements(), id);
    let identity = journal.identity(Some(id.slot_key()));
    trace.record(|| Event::DrawableFree(100));
    let replacement = if reuse {
        pointer
    } else {
        FrameId::from_bits(300 << 16)
    };
    drawable(&trace, 100, replacement.bits(), 99);
    views.fill(replacement);
    frame_set(&trace, &views, "new-set");
    journal.drain_events(&[]);
    let stale = fields(&mut journal, cx.elements(), id);
    assert_eq!(stale["current.frame.owner"], old["current.frame.owner"]);
    assert_eq!(stale["current.frame.retired"], "true");
    assert_eq!(
        stale["current.farray.2.owner"],
        old["current.farray.2.owner"]
    );
    cx.copy_current_to_next(id);
    cx.set_frame(id, false, observed_frame(replacement));
    cx.set_frames(id, false, observed_set(&views));
    journal.drain_events(&[]);
    let rebound = fields(&mut journal, cx.elements(), id);
    assert_eq!(identity, journal.identity(Some(id.slot_key())));
    assert_ne!(rebound["current.frame.owner"], old["current.frame.owner"]);
    assert_eq!(rebound["current.frame.index"], "99");
    assert_eq!(rebound["current.frame.retired"], "false");
    assert_eq!(rebound["current.farray.role"], "new-set");
    assert_ne!(
        rebound["current.farray.2.owner"],
        old["current.farray.2.owner"]
    );
    assert_eq!(rebound["next.frame.owner"], old["current.frame.owner"]);
    assert_eq!(rebound["next.frame.retired"], "true");
    assert_eq!(
        rebound["next.farray.2.owner"],
        old["current.farray.2.owner"]
    );
    assert_eq!(rebound["next.farray.role"], "old-set");
    rebound
}

#[test]
#[serial_test::serial]
fn unsampled_assignments_and_image_copies_survive_reuse() {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let id = cx.alloc_element().unwrap();
    let pointer = FrameId::from_bits(200 << 16);
    let views = [pointer; 3];
    drawable(&trace, 100, pointer.bits(), 7);
    frame_set(&trace, &views, "old-set");
    cx.set_frame(id, false, observed_frame(pointer));
    cx.set_frames(id, false, observed_set(&views));
    trace.record(|| Event::DrawableFree(100));
    drawable(&trace, 100, pointer.bits(), 99);
    frame_set(&trace, &views, "new-set");
    cx.copy_current_image_to_next(id);
    cx.set_frame(id, false, observed_frame(pointer));
    cx.set_frames(id, false, observed_set(&views));
    journal.drain_events(&[]);
    let observed = fields(&mut journal, cx.elements(), id);
    assert_eq!(observed["next.frame.index"], "7");
    assert_eq!(observed["next.frame.retired"], "true");
    assert_eq!(observed["next.farray.2.index"], "7");
    assert_eq!(observed["next.farray.role"], "old-set");
    assert_eq!(observed["current.frame.index"], "99");
    assert_eq!(observed["current.farray.2.index"], "99");
    assert_eq!(observed["current.farray.role"], "new-set");
    assert_ne!(
        observed["current.frame.owner"],
        observed["next.frame.owner"]
    );
}

#[test]
#[serial_test::serial]
fn array_edits_update_only_references_to_the_written_resource_generation() {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    cx.alloc_element().unwrap();
    let pointer = FrameId::from_bits(200 << 16);
    let mut views = [pointer; 3];
    drawable(&trace, 100, pointer.bits(), 7);
    frame_set(&trace, &views, "old-set");
    cx.reset_elements();
    let id = cx.alloc_element().unwrap();
    cx.set_frames(id, false, observed_set(&views));
    trace.record(|| Event::Frame {
        address: 201 << 16,
        owner: 100,
        index: 8,
    });
    edit_view(&trace, &mut views, FrameId::from_bits(201 << 16));
    cx.copy_current_to_next(id);
    journal.drain_events(&[]);
    let before = fields(&mut journal, cx.elements(), id);
    assert_eq!(before["current.farray.0.index"], "8");
    assert_eq!(before["next.farray.0.index"], "8");
    trace.record(|| Event::DrawableFree(100));
    drawable(&trace, 100, pointer.bits(), 99);
    views.fill(pointer);
    frame_set(&trace, &views, "new-set");
    cx.set_frames(id, false, observed_set(&views));
    trace.record(|| Event::Frame {
        address: 201 << 16,
        owner: 100,
        index: 100,
    });
    edit_view(&trace, &mut views, FrameId::from_bits(201 << 16));
    journal.drain_events(&[]);
    let after = fields(&mut journal, cx.elements(), id);
    assert_eq!(after["current.farray.0.index"], "100");
    assert_eq!(after["next.farray.0.index"], "8");
    assert_eq!(after["next.farray.0.retired"], "true");
    assert_eq!(after["next.farray.2.owner"], before["next.farray.2.owner"]);
    assert_ne!(
        after["current.farray.2.owner"],
        after["next.farray.2.owner"]
    );
}

#[test]
#[serial_test::serial]
fn image_copies_between_poses_keep_the_source_identity() {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let id = cx.alloc_element().unwrap();
    let key = id.slot_key();
    let pointer = FrameId::from_bits(200 << 16);
    let views = [pointer; 3];
    drawable(&trace, 100, pointer.bits(), 7);
    frame_set(&trace, &views, "old-set");
    cx.set_frame(id, false, observed_frame(pointer));
    cx.set_frames(id, false, observed_set(&views));
    trace.record(|| Event::DrawableFree(100));
    drawable(&trace, 100, pointer.bits(), 99);
    cx.copy_current_image_to_next(id);
    cx.set_frame(id, false, observed_frame(pointer));
    journal.drain_events(&[]);
    let frame = |journal: &Journal, image| {
        journal.bindings.frames[&ImageSlot::Element(key, image)]
            .frame
            .clone()
    };
    let old = frame(&journal, ElementImage::NextFrame);
    let new = frame(&journal, ElementImage::CurrentFrame);
    assert_eq!(old.1, 7);
    assert_eq!(new.1, 99);
    assert_ne!(old.0, new.0);
    cx.copy_next_to_current(id);
    journal.drain_events(&[]);
    assert_eq!(frame(&journal, ElementImage::CurrentFrame).1, 7);
    assert_eq!(
        journal.bindings.sets[&ImageSlot::Element(key, ElementImage::CurrentFrames)].frames[2].1,
        7
    );
}

#[test]
#[serial_test::serial]
fn element_field_assignment_is_not_an_array_edit() {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let pointer = FrameId::from_bits(200 << 16);
    let storage = [pointer];
    drawable(&trace, 100, pointer.bits(), 7);
    frame_set(&trace, &storage, "former-array-storage");
    trace.record(|| Event::DrawableFree(100));
    let id = cx.alloc_element().unwrap();
    drawable(&trace, 100, pointer.bits(), 99);
    cx.set_frame(id, false, observed_frame(pointer));
    journal.drain_events(&[]);
    let observed = fields(&mut journal, cx.elements(), id);
    assert_eq!(observed["current.frame.index"], "99");
    assert_eq!(observed["current.frame.retired"], "false");
    let source = &journal.bindings.sources[&(storage.as_ptr() as usize)];
    assert_eq!(source.frames[0].1, 7);
    assert_ne!(source.frames[0].0, observed["current.frame.owner"]);
}

#[test]
#[serial_test::serial]
fn unsampled_whole_element_copies_keep_all_image_owners_after_storage_reuse() {
    assert_eq!(whole_element_copy(false), whole_element_copy(true));
}

fn whole_element_copy(reuse: bool) -> Fields {
    let (_directory, mut journal) = journal();
    let trace = journal.sink().clone();
    let mut game = game(&trace);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let source = cx.alloc_element().unwrap_or_else(|| panic!("element"));
    let pointer = FrameId::from_bits(200 << 16);
    let mut views = [pointer; 3];
    drawable(&trace, 100, pointer.bits(), 7);
    trace.observe_views(&views, "old-clone-set", |p| p.bits());
    cx.set_frame(source, false, observed_frame(pointer));
    cx.set_frames(source, false, observed_set(&views));
    cx.copy_current_to_next(source);
    cx.set_intersect_frame(source, observed_frame(pointer));
    let copy = cx.alloc_element().unwrap_or_else(|| panic!("element"));
    cx.copy_allocated_element(copy, source);
    journal.drain_events(&[]);
    let generation = journal.identity(Some(copy.slot_key()));
    trace.record(|| Event::DrawableFree(100));
    let replacement = if reuse {
        pointer
    } else {
        FrameId::from_bits(300 << 16)
    };
    drawable(&trace, 100, replacement.bits(), 99);
    views.fill(replacement);
    trace.observe_views(&views, "replacement-clone-set", |p| p.bits());
    journal.drain_events(&[]);
    let mut observed = fields(&mut journal, cx.elements(), copy);
    journal.write_element_frame(
        copy.slot_key(),
        ElementImage::IntersectFrame,
        cx.elements()[copy]
            .intersect_control
            .intersect_stamp
            .frame
            .bits(),
        &mut observed,
        "intersect",
    );
    for name in [
        "current.frame",
        "next.frame",
        "intersect",
        "current.farray.0",
        "current.farray.1",
        "current.farray.2",
        "next.farray.0",
        "next.farray.1",
        "next.farray.2",
    ] {
        assert_eq!(observed[&format!("{name}.index")], "7");
        assert_eq!(observed[&format!("{name}.retired")], "true");
    }
    assert_eq!(observed["current.farray.role"], "old-clone-set");
    assert_eq!(observed["next.farray.role"], "old-clone-set");
    assert_eq!(generation, journal.identity(Some(copy.slot_key())));
    observed
}
