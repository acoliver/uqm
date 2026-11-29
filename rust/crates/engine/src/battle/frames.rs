//! Frame-array identity and shared ownership of its loaded drawables.

#[cfg(test)]
use super::super::Kernel as KernelOwner;
use super::ShipId;
use crate::graphics::drawable::FrameId;
use crate::graphics::drawable::{retain_frames, DrawableLease};
use crate::graphics::renderer::Renderer;
use std::{cell::Cell, rc::Rc};

struct Array {
    views: [Cell<FrameId>; 3],
    leases: Vec<DrawableLease>,
    #[cfg(any(test, feature = "test-support"))]
    _fixture: Option<Box<dyn std::any::Any>>,
    source: Option<usize>,
}

#[derive(Clone, Default)]
pub struct FrameArray(Option<Rc<Array>>);
impl FrameArray {
    pub const EMPTY: Self = Self(None);

    pub fn retain(renderer: &Renderer, views: [FrameRef<'_>; 3]) -> Self {
        Self::from_raw(renderer, views.map(FrameRef::raw), None)
    }

    /// Retain registered frames of `renderer`, rejecting unknown or retired
    /// addresses.
    pub fn from_native(renderer: &Renderer, views: [FrameId; 3]) -> Self {
        Self::from_raw(renderer, views, None)
    }

    fn from_raw(renderer: &Renderer, views: [FrameId; 3], source: Option<usize>) -> Self {
        let leases = retain_frames(renderer, &views);
        Self(Some(Rc::new(Array {
            views: views.map(|frame| {
                Cell::new(if frame.is_null() {
                    frame
                } else {
                    leases
                        .iter()
                        .find_map(|lease| lease.owns_frame(frame).then_some(frame))
                        .unwrap_or_else(|| panic!("frame has no owning drawable lease"))
                })
            }),
            leases,
            #[cfg(any(test, feature = "test-support"))]
            _fixture: None,
            source,
        })))
    }

    pub fn view(&self, index: usize) -> FrameRef<'_> {
        FrameRef {
            raw: self
                .0
                .as_ref()
                .map_or(FrameId::NULL, |a| a.views[index].get()),
            owner: self,
            resolution: index,
            identity: FrameOwner::Drawable,
        }
    }

    pub fn views(&self) -> [FrameRef<'_>; 3] {
        std::array::from_fn(|index| self.view(index))
    }

    fn set_view(&self, trace: &Sink, index: usize, frame: FrameRef<'_>) {
        let array = self
            .0
            .as_ref()
            .unwrap_or_else(|| panic!("absent frame array"));
        let view = &array.views[index];
        trace.record(|| Event::ImageFrame {
            slot: view.as_ptr() as usize,
            address: frame.raw().bits(),
            source_view: true,
        });
        view.set(frame.raw());
    }

    pub fn replace_view(&self, trace: &Sink, index: usize, frame: FrameRef<'_>) {
        let array = self
            .0
            .as_ref()
            .unwrap_or_else(|| panic!("absent frame array"));
        let previous = array.views[index].get();
        assert!(
            (previous.is_null() && frame.is_absent())
                || array
                    .leases
                    .iter()
                    .any(|lease| lease.owns_frame(previous) && lease.owns_frame(frame.raw())),
            "owning frame slot cannot change drawable"
        );
        self.set_view(trace, index, frame);
    }

    fn frame_index(&self, resolution: usize, frame: FrameId) -> usize {
        if frame.is_null() {
            return 0;
        }
        let array = self
            .0
            .as_ref()
            .unwrap_or_else(|| panic!("absent frame array"));
        let base = array.views[resolution].get();
        #[cfg(any(test, feature = "test-support"))]
        if array._fixture.is_some() {
            assert_eq!(base, frame);
            return 0;
        }
        array
            .leases
            .iter()
            .find(|lease| lease.owns_frame(base))
            .and_then(|lease| lease.frame_index(frame))
            .unwrap_or_else(|| panic!("frame has no owning drawable lease"))
    }

    fn indexed(&self, resolution: usize, index: usize) -> FrameId {
        let base = self.view(resolution).raw();
        if base.is_null() {
            return base;
        }
        let array = self
            .0
            .as_ref()
            .unwrap_or_else(|| panic!("absent frame array"));
        #[cfg(any(test, feature = "test-support"))]
        if array._fixture.is_some() {
            assert_eq!(index, 0);
            return base;
        }
        array
            .leases
            .iter()
            .find(|lease| lease.owns_frame(base))
            .and_then(|lease| lease.frame(index))
            .unwrap_or_else(|| panic!("frame index outside owning drawable"))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(views: [FrameId; 3], resource: impl std::any::Any) -> Self {
        Self::fixture_source(views, resource, None)
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture_source(
        views: [FrameId; 3],
        resource: impl std::any::Any,
        source: Option<usize>,
    ) -> Self {
        Self(Some(Rc::new(Array {
            views: views.map(Cell::new),
            leases: Vec::new(),
            _fixture: Some(Box::new(resource)),
            source,
        })))
    }

    pub fn observe(&self, trace: &Sink, role: &str) {
        if self.is_absent() {
            return;
        }
        trace.record(|| Event::FrameSet {
            address: self.as_ptr() as usize,
            frames: self
                .views()
                .iter()
                .map(|frame| frame.raw().bits())
                .collect(),
            role: role.into(),
        });
    }

    pub fn retire_views(&self, trace: &Sink) {
        if self.is_absent() {
            return;
        }
        trace.record(|| Event::FrameSet {
            address: self.as_ptr() as usize,
            frames: vec![0; 3],
            role: "animation".into(),
        });
    }

    fn source_address(&self) -> usize {
        self.0
            .as_ref()
            .and_then(|array| array.source)
            .unwrap_or(self.as_ptr() as usize)
    }

    pub fn is_absent(&self) -> bool {
        self.0.is_none()
    }

    pub fn as_ptr(&self) -> *mut FrameId {
        self.0
            .as_ref()
            .map_or(std::ptr::null_mut(), |array| array.views[0].as_ptr().cast())
    }
}
impl std::fmt::Debug for FrameArray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("FrameArray").field(&self.as_ptr()).finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Ship,
    Weapon,
    Special,
}
impl From<usize> for Role {
    fn from(index: usize) -> Self {
        match index {
            0 => Self::Ship,
            1 => Self::Weapon,
            2 => Self::Special,
            _ => panic!("invalid frame role {index}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedFrames {
    Asteroid,
    Explosion,
    Blast,
    Stars,
    Hyperspace(u8),
    Portal,
    Flagship,
    Planet,
    GroupIcon(crate::collections::pool::SlotKey),
    Fixture(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOwner {
    Ship(ShipId, Role),
    Shared(SharedFrames),
    Drawable,
}

#[derive(Clone, Debug)]
pub struct FrameSetRef {
    pub owner: FrameOwner,
    frames: FrameArray,
}
impl FrameSetRef {
    pub fn ship(ship: ShipId, role: Role, frames: FrameArray) -> Self {
        Self {
            owner: FrameOwner::Ship(ship, role),
            frames,
        }
    }

    pub fn shared(role: SharedFrames, frames: FrameArray) -> Self {
        Self {
            owner: FrameOwner::Shared(role),
            frames,
        }
    }

    pub fn view(&self, index: usize) -> FrameRef<'_> {
        self.frames.view(index).owned_by(self.owner)
    }

    pub fn raw(&self) -> *mut FrameId {
        self.frames.source_address() as *mut FrameId
    }
}
impl PartialEq for FrameSetRef {
    fn eq(&self, other: &Self) -> bool {
        // A catalog ship can load a replacement descriptor while old projectiles retain its frames.
        self.owner == other.owner && self.frames.as_ptr() == other.frames.as_ptr()
    }
}
impl Eq for FrameSetRef {}

/// Optional image binding; a present set always owns its frame allocation lease.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frames(Option<FrameSetRef>);
impl Frames {
    pub const ABSENT: Self = Self(None);

    pub fn ship(ship: ShipId, role: Role, frames: FrameArray) -> Self {
        Self(Some(FrameSetRef::ship(ship, role, frames)))
    }

    pub fn shared(role: SharedFrames, frames: FrameArray) -> Self {
        Self(Some(FrameSetRef::shared(role, frames)))
    }

    pub fn view(&self, index: usize) -> FrameRef<'_> {
        self.0
            .as_ref()
            .map_or_else(|| FrameArray::EMPTY.view(index), |set| set.view(index))
    }

    pub fn is_absent(&self) -> bool {
        self.0.is_none()
    }

    pub fn raw(&self) -> *mut FrameId {
        self.0
            .as_ref()
            .map_or(std::ptr::null_mut(), FrameSetRef::raw)
    }

    pub fn retain_shared(renderer: &Renderer, role: SharedFrames, source: &[FrameId]) -> Self {
        let count = source.len();
        assert!(
            count == 1 || count == 3,
            "invalid native frame array length {count}"
        );
        let raw = std::array::from_fn(|index| source[index.min(count - 1)]);
        Self::shared(
            role,
            FrameArray::from_raw(renderer, raw, Some(source.as_ptr() as usize)),
        )
    }
}

/// A view cannot outlive the array retaining its drawable allocation.
#[derive(Clone, Copy, Debug)]
pub struct FrameRef<'a> {
    raw: FrameId,
    owner: &'a FrameArray,
    resolution: usize,
    identity: FrameOwner,
}
impl FrameRef<'_> {
    pub fn raw(self) -> FrameId {
        self.raw
    }
    pub fn is_absent(self) -> bool {
        self.raw.is_null()
    }
    pub(super) fn owned_by(mut self, owner: FrameOwner) -> Self {
        self.identity = owner;
        self
    }
    pub fn to_owned(self) -> FrameSelection {
        if self.is_absent() {
            return FrameSelection::ABSENT;
        }
        FrameSelection {
            set: Some(FrameSetRef {
                owner: self.identity,
                frames: self.owner.clone(),
            }),
            resolution: self.resolution,
            index: self.owner.frame_index(self.resolution, self.raw),
        }
    }
}
impl PartialEq for FrameRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}
impl Eq for FrameRef<'_> {}

/// Stored animation state retains the frame set and an allocation-relative index.
#[derive(Clone, Debug)]
pub struct FrameSelection {
    set: Option<FrameSetRef>,
    resolution: usize,
    index: usize,
}
impl FrameSelection {
    pub const ABSENT: Self = Self {
        set: None,
        resolution: 0,
        index: 0,
    };
    pub fn view(&self) -> FrameRef<'_> {
        match &self.set {
            Some(set) => FrameRef {
                raw: set.frames.indexed(self.resolution, self.index),
                owner: &set.frames,
                resolution: self.resolution,
                identity: set.owner,
            },
            None => FrameArray::EMPTY.view(0),
        }
    }
    pub fn raw(&self) -> FrameId {
        self.view().raw()
    }
    pub fn is_absent(&self) -> bool {
        self.set.is_none()
    }
    pub(super) fn with_raw(&self, raw: FrameId) -> Self {
        if raw.is_null() {
            return Self::ABSENT;
        }
        let set = self
            .set
            .as_ref()
            .unwrap_or_else(|| panic!("absent frame selection"));
        Self {
            set: self.set.clone(),
            resolution: self.resolution,
            index: set.frames.frame_index(self.resolution, raw),
        }
    }
    /// Retain the allocation registered in `renderer` without dereferencing
    /// the supplied address. Unknown or expired addresses are rejected.
    pub fn retain(renderer: &Renderer, raw: FrameId) -> Self {
        FrameArray::from_raw(renderer, [raw; 3], None)
            .view(0)
            .to_owned()
    }
}
impl PartialEq for FrameSelection {
    fn eq(&self, other: &Self) -> bool {
        self.raw() == other.raw()
    }
}
impl Eq for FrameSelection {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn bounded_shared_sources_preserve_identity_and_snapshot_slots() {
        let renderer = crate::graphics::renderer::Renderer::new();
        let mut source = [FrameId::NULL; 3];
        let address = source.as_mut_ptr();
        let frames = Frames::retain_shared(&renderer, SharedFrames::Blast, &source);
        assert_eq!(frames.raw(), address);
        for index in 0..3 {
            assert!(frames.view(index).is_absent());
        }
        let single = [FrameId::NULL];
        let frames = Frames::retain_shared(&renderer, SharedFrames::Stars, &single);
        assert_eq!(frames.raw(), single.as_ptr().cast_mut());
        assert!(frames.view(2).is_absent());
    }

    #[test]
    #[should_panic(expected = "invalid native frame array length 2")]
    fn bounded_shared_sources_reject_invalid_lengths() {
        let renderer = crate::graphics::renderer::Renderer::new();
        Frames::retain_shared(&renderer, SharedFrames::Blast, &[FrameId::NULL; 2]);
    }

    #[test]
    fn replacement_descriptor_has_distinct_frames_even_for_the_same_ship_and_role() {
        let mut kernel = KernelOwner::new();
        kernel.reset_ship_capacity(0, 1);
        let mut ships = kernel.ships(0);
        let link = ships.alloc().unwrap();
        let ship = ships.ship_id(link);
        let old = Frames::ship(
            ship,
            Role::Weapon,
            FrameArray::fixture([FrameId::NULL; 3], ()),
        );
        let replacement = Frames::ship(
            ship,
            Role::Weapon,
            FrameArray::fixture([FrameId::NULL; 3], ()),
        );
        assert_eq!(old, old.clone());
        assert_ne!(old, replacement);
    }

    #[test]
    #[serial_test::serial]
    fn native_sources_snapshot_views_without_borrowing_source_storage() {
        let renderer = crate::graphics::renderer::Renderer::new();
        let frames = {
            let mut source = [FrameId::NULL; 3];
            let address = source.as_mut_ptr();
            let frames = Frames::retain_shared(&renderer, SharedFrames::Blast, &source);
            assert_eq!(frames.raw(), address);
            frames
        };
        for index in 0..3 {
            assert!(frames.view(index).is_absent());
        }
    }

    #[test]
    #[serial_test::serial]
    fn absent_arrays_do_not_publish_a_frame_source() {
        let trace = Sink::recording();
        FrameArray::EMPTY.observe(&trace, "absent");
        FrameArray::EMPTY.retire_views(&trace);
        assert!(trace.drain().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn array_edits_and_retirement_observe_storage_without_releasing_clones() {
        let trace = Sink::recording();
        let array = FrameArray::fixture([FrameId::NULL; 3], ());
        let copied = array.clone();
        array.observe(&trace, "test-array");
        array.set_view(&trace, 1, FrameArray::EMPTY.view(0));
        array.retire_views(&trace);
        let events = trace.drain();
        assert!(
            matches!(&events[0], Event::FrameSet { address, frames, role } if *address == array.as_ptr() as usize && frames == &[0; 3] && role == "test-array")
        );
        assert!(matches!(
            &events[1],
            Event::ImageFrame {
                address: 0,
                source_view: true,
                ..
            }
        ));
        assert!(
            matches!(&events[2], Event::FrameSet { frames, role, .. } if frames == &[0; 3] && role == "animation")
        );
        assert!(copied.views().iter().all(|view| view.is_absent()));
    }
}

#[cfg(test)]
mod replacement_tests {
    use super::*;
    #[test]
    #[serial_test::serial]
    fn replacement_rejects_a_foreign_drawable_but_accepts_a_sibling_frame() {
        let renderer = crate::graphics::renderer::Renderer::new();
        let a = LoadedDrawable::create(&renderer, 0, 1, 1, 2).unwrap();
        let b = LoadedDrawable::create(&renderer, 0, 1, 1, 1).unwrap();
        let owner = FrameArray::from_native(&renderer, [a.first_frame(); 3]);
        let first = owner.view(0);
        let siblings = FrameArray::from_native(&renderer, [a.first_frame().at(1); 3]);
        let sibling = siblings.view(0);
        let other = FrameArray::from_native(&renderer, [b.first_frame(); 3]);
        let foreign = other.view(0);
        let array = FrameArray::retain(&renderer, [first; 3]);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| array.replace_view(
                &Sink::default(),
                0,
                foreign
            )))
            .is_err()
        );
        assert_eq!(array.view(0), first);
        let set = FrameSetRef::shared(SharedFrames::Blast, array.clone());
        let selected = set.view(0).to_owned();
        assert_eq!(
            selected
                .set
                .as_ref()
                .unwrap_or_else(|| panic!("absent selection"))
                .owner,
            set.owner
        );
        array.replace_view(&Sink::default(), 0, sibling);
        assert_eq!(array.view(0), sibling);
        assert_eq!(selected.raw(), first.raw());
        assert_eq!(selected.with_raw(sibling.raw()).raw(), sibling.raw());
    }
}

use crate::collections::observation::{Event, Sink};
use crate::graphics::drawable::LoadedDrawable;

/// Clear every slot, releasing each distinct drawable once; false when a
/// release failed.
fn release_images<const N: usize>(
    frames: &mut [FrameId; N],
    mut destroy: impl FnMut(FrameId) -> bool,
) -> bool {
    let mut freed = [FrameId::NULL; N];
    let mut result = true;
    for i in 0..N {
        let frame = frames[i];
        if !frame.is_null() {
            if !freed[..i].contains(&frame) && !destroy(frame) {
                result = false;
            }
            freed[i] = frame;
            frames[i] = FrameId::NULL;
        }
    }
    result
}

/// Load a graphic resource and hand its ownership to the returned frame.
pub fn load_graphic(
    renderer: &Renderer,
    content: &crate::resource::Content,
    key: &std::ffi::CStr,
) -> Result<FrameId, crate::resource::AssetLoadError> {
    LoadedDrawable::load(renderer, content, key).map(LoadedDrawable::into_frame)
}

pub fn load_animation(
    renderer: &Renderer,
    content: &crate::resource::Content,
    trace: &Sink,
    frames: &mut [FrameId; 3],
    keys: [Option<&std::ffi::CStr>; 3],
    role: &str,
) -> Result<bool, crate::resource::AssetLoadError> {
    let Some(big) = keys[0] else { return Ok(false) };
    let mut frame = load_graphic(renderer, content, big)?;
    frames[0] = frame;
    for (index, key) in keys[1..].iter().enumerate() {
        if let Some(key) = key {
            frame = load_graphic(renderer, content, key)?;
        }
        frames[index + 1] = frame;
    }
    trace.observe_views(frames, role, |frame| frame.bits());
    Ok(true)
}

/// Release frames loaded by [`load_animation`] or [`load_graphic`].
pub fn free_image<const N: usize>(
    renderer: &Renderer,
    trace: &Sink,
    frames: &mut [FrameId; N],
    role: &str,
) -> u32 {
    let _held = retain_frames(renderer, frames);
    let freed = release_images(frames, |frame| {
        drop(LoadedDrawable::from_frame(renderer, frame));
        true
    });
    trace.observe_views(frames, role, |frame| frame.bits());
    freed as u32
}

#[cfg(test)]
mod animation_release_tests {
    use super::*;
    #[test]
    fn one_frame_and_empty_sets_use_the_same_release_contract() {
        let renderer = crate::graphics::renderer::Renderer::new();
        let owner = LoadedDrawable::create(&renderer, 0, 1, 1, 1).unwrap();
        let frame = owner.first_frame();
        let mut frames = [frame];
        let mut destroyed = vec![];
        assert!(release_images(&mut frames, |frame| {
            destroyed.push(frame);
            true
        }));
        assert_eq!(destroyed, [frame]);
        assert_eq!(frames, [FrameId::NULL]);
        let mut empty: [FrameId; 0] = [];
        assert!(release_images(&mut empty, |_| panic!("empty frame set")));
    }
    #[test]
    fn aliases_are_destroyed_once_and_all_slots_are_cleared() {
        let renderer = crate::graphics::renderer::Renderer::new();
        let owner = LoadedDrawable::create(&renderer, 0, 1, 1, 2).unwrap();
        let a = owner.first_frame();
        let b = a.at(1);
        let mut frames = [a, b, a];
        let mut destroyed = vec![];
        assert!(!release_images(&mut frames, |frame| {
            destroyed.push(frame);
            frame != a
        }));
        assert_eq!(destroyed, [a, b]);
        assert_eq!(frames, [FrameId::NULL; 3]);
    }
    #[test]
    fn null_slots_do_not_own_resources() {
        let mut frames = [FrameId::NULL; 3];
        assert!(release_images(&mut frames, |_| panic!(
            "null frame destroyed"
        )));
    }
}
