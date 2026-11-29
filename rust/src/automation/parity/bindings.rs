//! Image assignments and copies retain the identity observed at the write boundary.
use super::{Fields, Journal};
use std::collections::BTreeMap;
use uqm_engine::collections::observation::{ElementImage, ImageCopy, SlotKey};

type Frame = (String, u16);

#[derive(Clone)]
struct FrameReference {
    address: usize,
    frame: Frame,
}
#[derive(Clone)]
struct SetReference {
    address: usize,
    role: Option<String>,
    frames: Vec<Frame>,
    source: Option<u64>,
}
struct SourceSet {
    generation: u64,
    frames: Vec<Frame>,
    role: String,
}
/// Where a frame or frame set is stored: an image field of an element, or
/// engine-global storage outside the element table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ImageSlot {
    Element(SlotKey, ElementImage),
    Global(usize),
}
#[derive(Default)]
pub(super) struct Bindings {
    frames: BTreeMap<ImageSlot, FrameReference>,
    sets: BTreeMap<ImageSlot, SetReference>,
    sources: BTreeMap<usize, SourceSet>,
    next_source: u64,
}

impl Bindings {
    pub(super) fn clear_elements(&mut self) {
        self.frames.clear();
        self.sets.clear();
    }
}

impl Journal {
    pub(super) fn observe_image_event(
        &mut self,
        event: uqm_engine::collections::observation::Event,
    ) {
        use uqm_engine::collections::observation::Event;
        match event {
            Event::FrameSet {
                address,
                frames,
                role,
            } => self.observe_frame_set(address, frames, role),
            Event::ImageFrame {
                slot,
                address,
                source_view,
            } => {
                if source_view {
                    let frame = self.frame_identity(address);
                    assert!(
                        self.update_source_view(slot, &frame),
                        "unregistered source view at {slot:#x}"
                    );
                } else {
                    self.assign_image_frame(ImageSlot::Global(slot), address);
                }
            }
            Event::ElementFrame {
                element,
                image,
                frame,
            } => self.assign_image_frame(ImageSlot::Element(element, image), frame),
            Event::ElementSet {
                element,
                image,
                frames,
                single,
            } => self.assign_image_set(ImageSlot::Element(element, image), frames, single),
            Event::ElementCopy {
                target,
                source,
                images,
            } => self.copy_images(target, source, images),
            _ => unreachable!("non-image event dispatched to image observer"),
        }
    }

    pub(super) fn forget_element_images(&mut self, element: SlotKey) {
        let owned =
            |slot: &ImageSlot| matches!(slot, ImageSlot::Element(key, _) if *key == element);
        self.bindings.frames.retain(|slot, _| !owned(slot));
        self.bindings.sets.retain(|slot, _| !owned(slot));
    }

    fn assign_image_frame(&mut self, slot: ImageSlot, address: usize) {
        let frame = self.frame_identity(address);
        self.bindings
            .frames
            .insert(slot, FrameReference { address, frame });
    }

    // An in-place animation edit changes this resource generation, not references
    // to an earlier resource that occupied the same array storage.
    fn update_source_view(&mut self, slot: usize, frame: &Frame) -> bool {
        // a source array holds one frame handle per view
        let width = std::mem::size_of::<uqm_engine::graphics::drawable::FrameId>();
        let Some((&base, source)) = self.bindings.sources.range_mut(..=slot).next_back() else {
            return false;
        };
        let offset = slot - base;
        if !offset.is_multiple_of(width) || offset / width >= source.frames.len() {
            return false;
        }
        let view = offset / width;
        source.frames[view] = frame.clone();
        for reference in self.bindings.sets.values_mut() {
            if reference.source == Some(source.generation) {
                reference.frames[view] = frame.clone();
            }
        }
        true
    }

    pub(in crate::automation) fn observe_frame_set(
        &mut self,
        address: usize,
        frames: Vec<usize>,
        role: String,
    ) {
        let identities: Vec<_> = frames
            .iter()
            .map(|frame| self.frame_identity(*frame))
            .collect();
        // Engine-global arrays own stable storage across reloads. Descriptor
        // arrays instead acquire a new source generation at each load boundary.
        let generation = match self.bindings.sources.get(&address) {
            Some(source) if role.starts_with("engine-global:") => source.generation,
            _ => {
                self.bindings.next_source += 1;
                self.bindings.next_source
            }
        };
        for reference in self.bindings.sets.values_mut() {
            if reference.source == Some(generation) {
                reference.frames = identities.clone();
                reference.role = Some(role.clone());
            }
        }
        self.bindings.sources.insert(
            address,
            SourceSet {
                generation,
                frames: identities,
                role: role.clone(),
            },
        );
        self.register_frame_set(address, frames, role);
    }

    fn assign_image_set(&mut self, slot: ImageSlot, address: usize, single: Option<usize>) {
        if let Some(frame) = single {
            let role = match self.bindings.sources.get(&address) {
                Some(source) if source.role.starts_with("engine-global:") => source.role.clone(),
                _ => format!("frame-single:{}", self.frame_identity(frame).0),
            };
            self.observe_frame_set(address, vec![frame], role);
        }
        let frames = self.set_identity(address);
        let role = (address != 0).then(|| self.frame_role(address));
        self.bindings.sets.insert(
            slot,
            SetReference {
                address,
                role,
                frames,
                source: self
                    .bindings
                    .sources
                    .get(&address)
                    .map(|source| source.generation),
            },
        );
    }

    /// Bindings follow copied image fields, replacing what the targets held.
    fn copy_images(&mut self, target: SlotKey, source: SlotKey, images: ImageCopy) {
        let slot = |element, image| ImageSlot::Element(element, image);
        let pairs = images.pairs();
        let frames: Vec<_> = pairs
            .iter()
            .filter_map(|&(from, to)| {
                let reference = self.bindings.frames.get(&slot(source, from))?;
                Some((slot(target, to), reference.clone()))
            })
            .collect();
        let sets: Vec<_> = pairs
            .iter()
            .filter_map(|&(from, to)| {
                let reference = self.bindings.sets.get(&slot(source, from))?;
                Some((slot(target, to), reference.clone()))
            })
            .collect();
        for &(_, to) in pairs {
            self.bindings.frames.remove(&slot(target, to));
            self.bindings.sets.remove(&slot(target, to));
        }
        self.bindings.frames.extend(frames);
        self.bindings.sets.extend(sets);
    }

    pub(in crate::automation) fn write_element_frame(
        &mut self,
        element: SlotKey,
        image: ElementImage,
        address: usize,
        fields: &mut Fields,
        prefix: &str,
    ) {
        let slot = ImageSlot::Element(element, image);
        if !self.bindings.frames.contains_key(&slot) {
            self.assign_image_frame(slot, address);
        }
        let reference = &self.bindings.frames[&slot];
        assert_eq!(
            reference.address, address,
            "unobserved frame assignment to {element:?}.{image:?}"
        );
        self.write_frame_identity(&reference.frame, fields, prefix);
    }

    fn set_identity(&self, address: usize) -> Vec<Frame> {
        if address == 0 {
            return vec![self.frame_identity(0)];
        }
        if let Some(source) = self.bindings.sources.get(&address) {
            assert!(!source.frames.is_empty(), "registered frame set is empty");
            return source.frames.clone();
        }
        let views = self
            .frame_set(address)
            .unwrap_or_else(|| panic!("unregistered element frame set at {address:#x}"));
        assert!(!views.is_empty(), "registered frame set is empty");
        views
            .iter()
            .map(|frame| self.frame_identity(*frame))
            .collect()
    }

    pub(in crate::automation) fn write_element_frame_set(
        &mut self,
        element: SlotKey,
        image: ElementImage,
        address: usize,
        fields: &mut Fields,
        prefix: &str,
    ) {
        let slot = ImageSlot::Element(element, image);
        if !self.bindings.sets.contains_key(&slot) {
            self.assign_image_set(slot, address, None);
        }
        // Snapshot registration may refine a resource's descriptor label. Only
        // the same observed source generation can receive that label.
        if self
            .bindings
            .sources
            .get(&address)
            .is_some_and(|source| self.bindings.sets[&slot].source == Some(source.generation))
        {
            let role = self.frame_role(address);
            self.bindings
                .sets
                .get_mut(&slot)
                .unwrap_or_else(|| unreachable!())
                .role = Some(role);
        }
        let reference = &self.bindings.sets[&slot];
        assert_eq!(
            reference.address, address,
            "unobserved frame-set assignment to {element:?}.{image:?}"
        );
        self.write_frame_identity(&reference.frames[0], fields, prefix);
        if let Some(role) = &reference.role {
            fields.insert(format!("{prefix}.role"), role.clone());
            for (view, frame) in reference.frames.iter().enumerate() {
                self.write_frame_identity(frame, fields, &format!("{prefix}.{view}"));
            }
        }
    }

    pub(super) fn frame_identity(&self, address: usize) -> Frame {
        if address == 0 {
            ("none".into(), 0)
        } else {
            self.frames
                .get(&address)
                .cloned()
                .unwrap_or_else(|| panic!("unobserved frame allocation at {address:#x}"))
        }
    }

    pub(super) fn write_frame_identity(&self, frame: &Frame, fields: &mut Fields, prefix: &str) {
        fields.insert(format!("{prefix}.owner"), frame.0.clone());
        fields.insert(format!("{prefix}.index"), frame.1.to_string());
        fields.insert(
            format!("{prefix}.retired"),
            self.retired_drawables.contains(&frame.0).to_string(),
        );
    }
}

#[cfg(test)]
mod tests;
