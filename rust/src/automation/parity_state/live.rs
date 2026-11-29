//! Synchronous game-thread graph borrowing and journal orchestration.
use super::Fields;
use super::{custom, elements, ships::Ship, value};
use crate::automation::parity::Journal;
use uqm_engine::battle::access::observe::ElementObservation;
use uqm_engine::battle::observation::ShipState;
use uqm_modes::battle::netplay::CrcState;

pub fn checkpoint(
    cx: &uqm_engine::battle::Cx<'_>,
    journal: &mut Journal,
    boundary: &str,
) -> std::io::Result<()> {
    let mut hooks = uqm_modes::battle::hook_registry::hooks();
    hooks.extend(crate::automation::parity_hooks::hooks());
    let mut fields = Fields::new();
    value(&mut fields, "mode", "boundary", boundary);
    let (queues, elements) = (
        std::array::from_fn::<_, 2, _>(|side| Ship::queue(cx.race_pool(side))),
        uqm_modes::battle::context_access::observe::elements(cx.elements(), |id| {
            cx.element_parent_key(id)
        }),
    );
    crate::automation::parity_mode::capture(&mut fields, cx.world, journal);
    let ships: [_; 2] = std::array::from_fn(|side| {
        queues[side]
            .iter()
            .enumerate()
            .map(|(slot, ship)| (format!("ships.{side}.{slot}"), ship))
            .collect::<Vec<_>>()
    });
    for side in &ships {
        for (prefix, ship) in side {
            journal.register_parent(ship.identity(), prefix.clone());
            journal.owner(ship.identity(), ship.side(), ship.species());
        }
    }
    journal.drain_events(&hooks);
    let space_active = journal.space_active;
    value(&mut fields, "mode", "space_active", space_active);
    for side in &ships {
        for (prefix, ship) in side {
            ship.write(&mut fields, prefix, journal);
            let resources = ship.resources();
            resources.register(journal, &journal.parent(Some(ship.identity())));
            resources.write(&mut fields, prefix, journal, &hooks);
        }
    }
    custom::pkunk_sound(&mut fields, cx.world);
    let seed = cx.world.random.seed();
    value(&mut fields, "mode", "rng", seed);
    let mut crc = CrcState::new();
    crc.process_u32(seed);
    for (index, element) in elements.iter().enumerate() {
        let prefix = format!("elements.{index}");
        elements::element(&mut fields, &prefix, element, journal, &hooks);
        visuals(&mut fields, &prefix, element, journal);
        uqm_modes::supermelee::netplay::checksum::crc_process_element(&mut crc, &element.state);
    }
    journal.checkpoint(cx.world.activity(), crc.finish(), &fields)
}

pub(in crate::automation) fn fighters(
    cx: &uqm_engine::battle::Cx<'_>,
) -> ([Option<ShipState>; 2], [u8; 2]) {
    {
        let mut fighters = [None, None];
        let mut next = cx.elements().head();
        while let Some(id) = next {
            next = cx.elements().succ(id);
            let e = cx.element(id);
            if e.flags & uqm_engine::battle::flags::PLAYER_SHIP as u16 == 0 {
                continue;
            }
            let side = match e.player {
                0 => 0,
                1 => 1,
                _ => continue,
            };
            if let uqm_engine::battle::Parent::Ship(owner) = cx.parent(id) {
                fighters[side] = Some(ShipState {
                    x: i32::from(e.current.location.x),
                    y: i32::from(e.current.location.y),
                    facing: (cx.ship_state(owner).facing % 16) as u8,
                    crew: e.hits,
                });
            }
        }
        (fighters, cx.b.counters)
    }
}

fn visuals(fields: &mut Fields, prefix: &str, element: &ElementObservation, journal: &mut Journal) {
    use uqm_engine::collections::observation::ElementImage;
    for (name, image, pointer) in [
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
        (
            "intersect.frame",
            ElementImage::IntersectFrame,
            element.intersect.intersect_stamp.frame,
        ),
    ] {
        journal.write_element_frame(
            element.identity,
            image,
            pointer.bits(),
            fields,
            &format!("{prefix}.{name}"),
        );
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
        let address = array.raw() as usize;
        if address != 0 && journal.frame_set(address).is_none() {
            let first = array.view(0).raw();
            let mut frame = Fields::new();
            journal.write_frame(first.bits(), &mut frame, "frame");
            journal.register_frame_set(
                address,
                vec![first.bits()],
                format!("frame-single:{}", frame["frame.owner"]),
            );
        }
        journal.write_element_frame_set(
            element.identity,
            image,
            address,
            fields,
            &format!("{prefix}.{name}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::battle::{ElementId, ElementTable};
    use uqm_engine::collections::observation::{self, ElementImage, Event};

    fn observed_set(
        views: &[uqm_engine::graphics::drawable::FrameId],
    ) -> uqm_engine::battle::frames::Frames {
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

    fn visuals(
        fields: &mut Fields,
        prefix: &str,
        elements: &ElementTable,
        id: ElementId,
        journal: &mut Journal,
    ) {
        let observation = uqm_engine::battle::access::observe::element(elements, id, None);
        super::visuals(fields, prefix, &observation, journal);
    }

    fn observed_frame(
        raw: uqm_engine::graphics::drawable::FrameId,
    ) -> uqm_engine::battle::frames::FrameSelection {
        uqm_engine::battle::frames::FrameArray::fixture([raw; 3], ())
            .view(0)
            .to_owned()
    }

    #[test]
    fn visual_fields_include_the_borrowed_frame_array() {
        let directory = super::super::test_directory();
        let mut journal = Journal::create(directory.path())
            .unwrap_or_else(|error| panic!("create visual test journal: {error}"));
        let views = [uqm_engine::graphics::drawable::FrameId::from_bits(7 << 16)];
        let mut elements = ElementTable::with_capacity(1);
        let id = elements.alloc().unwrap();
        elements.fixture_record_mut(id).state.current.image.frame = observed_frame(views[0]);
        elements.fixture_record_mut(id).state.current.image.frames = observed_set(&views);
        journal.register_frame(views[0].bits(), 0, 7);
        journal.allocate(Some(id.slot_key()));
        let mut fields = Fields::new();
        visuals(&mut fields, "element", &elements, id, &mut journal);
        assert_eq!(fields["element.current.frame.index"], "7");
        assert_eq!(fields["element.current.farray.0.index"], "7");
        assert_eq!(fields["element.next.frame.owner"], "none");
    }

    #[test]
    fn linked_element_keeps_retired_frame_binding_until_its_slot_is_reallocated() {
        let directory = super::super::test_directory();
        let mut journal = Journal::create(directory.path()).expect("journal");
        let pointer = uqm_engine::graphics::drawable::FrameId::from_bits(9 << 16);
        let views = [pointer];
        let mut elements = ElementTable::with_capacity(1);
        let id = elements.alloc().unwrap();
        elements.fixture_record_mut(id).state.current.image.frame = observed_frame(pointer);
        elements.fixture_record_mut(id).state.current.image.frames = observed_set(&views);
        journal.allocate(Some(id.slot_key()));
        let owner = journal.register_resource(100, "drawable");
        journal.register_frame(pointer.bits(), 100, 7);
        journal.register_frame_set(
            views.as_ptr() as usize,
            vec![pointer.bits()],
            "old-set".into(),
        );
        let mut fields = Fields::new();
        visuals(&mut fields, "element", &elements, id, &mut journal);
        journal.retire_drawable(100);
        journal.register_resource(100, "drawable");
        journal.register_frame(pointer.bits(), 100, 99);
        journal.register_frame_set(
            views.as_ptr() as usize,
            vec![pointer.bits()],
            "new-set".into(),
        );
        visuals(&mut fields, "element", &elements, id, &mut journal);
        assert_eq!(fields["element.current.frame.owner"], owner);
        assert_eq!(fields["element.current.frame.index"], "7");
        assert_eq!(fields["element.current.frame.retired"], "true");
        assert_eq!(fields["element.current.farray.0.owner"], owner);
        assert_eq!(fields["element.current.farray.role"], "old-set");
        journal.allocate(Some(id.slot_key()));
        visuals(&mut fields, "element", &elements, id, &mut journal);
        assert_eq!(fields["element.current.frame.index"], "99");
        assert_eq!(fields["element.current.frame.retired"], "false");
        assert_eq!(fields["element.current.farray.role"], "new-set");
    }

    #[test]
    #[serial_test::serial]
    fn space_arrays_reload_all_views_with_fresh_and_reused_storage() {
        use uqm_engine::collections::observation::observe_views;
        observation::enable();
        observation::drain();
        for reuse in [false, true] {
            let directory = super::super::test_directory();
            let mut journal = Journal::create(directory.path()).expect("journal");
            let mut views = [uqm_engine::graphics::drawable::FrameId::NULL; 3];
            let mut elements = ElementTable::with_capacity(1);
            let id = elements.alloc().unwrap();
            let key = id.slot_key();
            journal.allocate(Some(key));
            let generation = journal.identity(Some(key));
            for cycle in 0..2 {
                let mut owners = Vec::new();
                for (view, frame) in views.iter_mut().enumerate() {
                    let owner = 100 + view + if reuse { 0 } else { cycle * 10 };
                    let address = (200 + view + if reuse { 0 } else { cycle * 10 }) << 16;
                    observation::record(|| Event::Drawable(owner));
                    observation::record(|| Event::Frame {
                        address,
                        owner,
                        index: 0,
                    });
                    *frame = uqm_engine::graphics::drawable::FrameId::from_bits(address);
                    owners.push(owner);
                }
                observe_views(&views, "engine-global:test-animation", |frame| frame.bits());
                elements.fixture_record_mut(id).state.current.image.frame =
                    observed_frame(views[0]);
                observation::record(|| Event::ElementFrame {
                    element: key,
                    image: ElementImage::CurrentFrame,
                    frame: views[0].bits(),
                });
                if cycle == 0 {
                    let set = observed_set(&views);
                    observation::record(|| Event::ElementSet {
                        element: key,
                        image: ElementImage::CurrentFrames,
                        frames: set.raw() as usize,
                        single: None,
                    });
                    elements.fixture_record_mut(id).state.current.image.frames = set;
                }
                journal.drain_events(&[]);
                assert_eq!(journal.identity(Some(key)), generation);
                let mut fields = Fields::new();
                visuals(&mut fields, "element", &elements, id, &mut journal);
                for (view, owner) in owners.into_iter().enumerate() {
                    assert_eq!(
                        fields[&format!("element.current.farray.{view}.owner")],
                        journal.resource(owner)
                    );
                    assert_eq!(
                        fields[&format!("element.current.farray.{view}.retired")],
                        "false"
                    );
                    observation::record(|| Event::DrawableFree(owner));
                }
                views.fill(uqm_engine::graphics::drawable::FrameId::NULL);
                observe_views(&views, "engine-global:test-animation", |frame| frame.bits());
                journal.drain_events(&[]);
                visuals(&mut fields, "element", &elements, id, &mut journal);
                assert_eq!(fields["element.current.frame.retired"], "true");
                for view in 0..3 {
                    assert_eq!(
                        fields[&format!("element.current.farray.{view}.owner")],
                        "none"
                    );
                }
                assert_eq!(
                    journal.frame_set(views.as_ptr() as usize),
                    Some([0, 0, 0].as_slice())
                );
            }
        }
    }

    #[test]
    fn element_observations_follow_link_order_by_journal_key() {
        let mut elements = ElementTable::with_capacity(3);
        let ids = std::array::from_fn::<_, 3, _>(|_| elements.alloc().unwrap());
        for id in [ids[1], ids[0], ids[2]] {
            elements.put(id);
        }
        let keys: Vec<_> =
            uqm_modes::battle::context_access::observe::elements(&elements, |_| None)
                .into_iter()
                .map(|e| e.identity)
                .collect();
        assert_eq!(keys, [ids[1], ids[0], ids[2]].map(ElementId::slot_key));
    }

    #[test]
    #[should_panic(expected = "already linked")]
    fn duplicate_display_insertion_fails_before_modifying_links() {
        let mut elements = uqm_engine::battle::ElementTable::with_capacity(2);
        let id = elements.alloc().unwrap();
        elements.put(id);
        elements.put(id);
    }
}
