//! Drawables and their frames, ported from drawable.c and pixmap.c
//! (GPL-2.0-or-later).
//!
//! A drawable is a numbered list of frames; each frame has a hot spot, a size
//! and, unless it is the screen, an image. Game state names frames with the
//! copyable [`FrameId`]. A drawable lives while its owner ([`LoadedDrawable`])
//! or any lease ([`DrawableLease`], [`ContextFrame`], a context's frame or
//! font effect) holds it. Frames and queued commands own live image storage.
//! The last holder hands the drawable's images to the draw queue, which
//! releases them after every draw queued before.
use super::canvas::scale::rescale_nearest;
use super::context::ContextLease;
use super::dcq::DrawCommand;
use super::geometry::{Extent, HotSpot, Point, Rect};
use super::image::{Image, ImageRef};
use super::renderer::Renderer;
use super::state::{self, Graphics};
use crate::collections::observation::Event;
use std::num::NonZeroU64;

/// C: `ROM_DRAWABLE`, `RAM_DRAWABLE` and `SCREEN_DRAWABLE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameKind {
    #[default]
    Rom,
    Ram,
    Screen,
}

/// C: `FRAME_DESC`.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub kind: FrameKind,
    pub hot_spot: HotSpot,
    pub bounds: Extent,
    pub image: Option<ImageRef>,
}

/// C: `DRAWABLE_DESC`.
#[derive(Debug)]
pub struct Drawable {
    pub flags: u8,
    pub frames: Vec<Frame>,
    leases: u32,
    owned: bool,
}

/// `CREATE_FLAGS`: the drawable's frames carry an alpha channel.
pub const WANT_ALPHA: u8 = 8;
/// `CREATE_FLAGS`: a pixel image.
pub const WANT_PIXMAP: u8 = 2;

/// A copyable name for a drawable (C: `DRAWABLE`). Names are never reused.
/// A drawable keeps the frame count it was made with, so the name carries
/// it and frame index arithmetic needs no renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DrawableId {
    key: NonZeroU64,
    frames: u16,
}

impl DrawableId {
    /// A stable number for observation journals, distinct from every
    /// [`FrameId::bits`].
    pub fn bits(self) -> usize {
        (self.key.get() as usize) << 16 | 0xffff
    }

    /// C: `GetFrameCount`.
    pub fn frame_count(self) -> u16 {
        self.frames
    }
}

/// A copyable name for one frame of a drawable (C: `FRAME`); the default is
/// the null frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FrameId(Option<(DrawableId, u16)>);

impl FrameId {
    pub const NULL: Self = Self(None);

    pub(crate) fn new(drawable: DrawableId, index: u16) -> Self {
        Self(Some((drawable, index)))
    }

    /// `None` for the null frame.
    pub fn non_null(self) -> Option<Self> {
        (!self.is_null()).then_some(self)
    }

    pub fn is_null(self) -> bool {
        self.0.is_none()
    }

    /// C: `GetFrameParentDrawable`.
    pub fn drawable(self) -> Option<DrawableId> {
        self.0.map(|(drawable, _)| drawable)
    }

    /// C: `GetFrameIndex`: zero for the null frame.
    pub fn index(self) -> u16 {
        self.0.map_or(0, |(_, index)| index)
    }

    /// A stable number for observation journals and opaque game handles;
    /// zero for the null frame.
    pub fn bits(self) -> usize {
        self.0.map_or(0, |(drawable, index)| {
            (drawable.key.get() as usize) << 16 | usize::from(index)
        })
    }

    /// The frame named by [`Self::bits`] in `renderer`; panics when its
    /// drawable was released.
    pub fn from_bits(renderer: &Renderer, bits: usize) -> Self {
        NonZeroU64::new((bits >> 16) as u64).map_or(Self::NULL, |key| {
            let frames = renderer.with(|g| g.drawable_entry(key).frames.len() as u16);
            Self::new(DrawableId { key, frames }, bits as u16)
        })
    }

    /// A frame name for fixtures that compare identities only: it names no
    /// drawable of any renderer, and its frame count is zero.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(bits: usize) -> Self {
        NonZeroU64::new((bits >> 16) as u64).map_or(Self::NULL, |key| {
            Self::new(DrawableId { key, frames: 0 }, bits as u16)
        })
    }

    /// C: `GetFrameCount`.
    pub fn count(self) -> u16 {
        self.drawable().map_or(0, DrawableId::frame_count)
    }

    /// C: `SetAbsFrameIndex`: the frame `index` modulo the frame count.
    pub fn at(self, index: u16) -> Self {
        self.at_of(index, self.count())
    }

    fn at_of(self, index: u16, count: u16) -> Self {
        let Some((drawable, _)) = self.0 else {
            return self;
        };
        Self::new(drawable, index % count)
    }

    /// C: `SetRelFrameIndex`.
    pub fn relative(self, offset: i16) -> Self {
        self.relative_of(offset, self.count())
    }

    fn relative_of(self, mut offset: i16, count: u16) -> Self {
        let Some((drawable, index)) = self.0 else {
            return self;
        };
        if offset < 0 {
            loop {
                offset = (i32::from(offset) + i32::from(count)) as i16;
                if offset >= 0 {
                    break;
                }
            }
        }
        let index = (i32::from(index as i16) + i32::from(offset)) % i32::from(count);
        Self::new(drawable, index as u16)
    }

    /// C: `SetEquFrameIndex`.
    pub fn equal_index(self, source: Self) -> Self {
        if self.is_null() || source.is_null() {
            Self::NULL
        } else {
            self.at(source.index())
        }
    }

    /// C: `IncFrameIndex`.
    pub fn next(self) -> Self {
        self.next_of(self.count())
    }

    fn next_of(self, count: u16) -> Self {
        let Some((drawable, index)) = self.0 else {
            return self;
        };
        if index + 1 < count {
            Self::new(drawable, index + 1)
        } else {
            Self::new(drawable, 0)
        }
    }

    /// C: `DecFrameIndex`.
    pub fn previous(self) -> Self {
        let Some((drawable, index)) = self.0 else {
            return self;
        };
        if index > 0 {
            Self::new(drawable, index - 1)
        } else {
            Self::new(drawable, self.count() - 1)
        }
    }

    /// C: `GetFrameRect`: the frame's bounds placed at minus its hot spot.
    pub fn rect(self, renderer: &Renderer) -> Option<Rect> {
        self.0.map(|_| renderer.with(|g| g.frame(self).rect()))
    }

    /// C: `GetFrameHot`.
    pub fn hot_spot(self, renderer: &Renderer) -> HotSpot {
        if self.is_null() {
            return HotSpot::default();
        }
        renderer.with(|g| g.frame(self).hot_spot)
    }

    /// C: `SetFrameHot`: returns the previous hot spot.
    pub fn set_hot_spot(self, renderer: &Renderer, hot: HotSpot) -> HotSpot {
        if self.is_null() {
            return HotSpot::default();
        }
        renderer.with(|g| std::mem::replace(&mut g.frame_mut(self).hot_spot, hot))
    }

    /// Replace the frame's bounds (a fixture's collision box); returns the
    /// previous bounds.
    pub fn set_bounds(self, renderer: &Renderer, bounds: Extent) -> Extent {
        renderer.with(|g| std::mem::replace(&mut g.frame_mut(self).bounds, bounds))
    }

    /// The image identity of a pixel frame and the identity of its mipmap
    /// companion, for zoom-level diagnostics.
    pub fn image_identity(self, renderer: &Renderer) -> Option<(u64, Option<u64>)> {
        self.0?;
        renderer.with(|g| {
            let image = g.frame(self).image.as_ref()?;
            Some((image.key(), g.images.get(image).mipmap_key()))
        })
    }

    /// C: `TFB_DrawScreen_SetMipmap` with the mipmap frame's hot spot: queue
    /// `mipmap` as this frame's trilinear companion.
    pub fn set_mipmap(self, renderer: &Renderer, mipmap: Self) {
        renderer.with(|g| {
            let image = g.frame(self).pixel_image().clone();
            let source = g.frame(mipmap);
            let hot = source.hot_spot;
            let mipmap = source.pixel_image().clone();
            g.enqueue(DrawCommand::SetMipmap { image, mipmap, hot });
        });
    }

    /// The frame's kind; `None` for the null frame.
    pub fn kind(self, renderer: &Renderer) -> Option<FrameKind> {
        self.0.map(|_| renderer.with(|g| g.frame(self).kind))
    }
}

impl Frame {
    fn rect(&self) -> Rect {
        Rect {
            corner: Point::new(
                self.hot_spot.x.wrapping_neg(),
                self.hot_spot.y.wrapping_neg(),
            ),
            extent: self.bounds,
        }
    }

    fn pixel_image(&self) -> &ImageRef {
        assert_ne!(
            self.kind,
            FrameKind::Screen,
            "screen frames require readback"
        );
        self.image
            .as_ref()
            .unwrap_or_else(|| panic!("frame has no pixel image"))
    }
}

/// The drawable registry: serial names, never reused.
#[derive(Debug, Default)]
pub(crate) struct Drawables {
    pub(crate) entries: std::collections::HashMap<NonZeroU64, Drawable>,
    next: u64,
}

impl Graphics {
    pub(crate) fn drawable(&self, drawable: DrawableId) -> &Drawable {
        self.drawable_entry(drawable.key)
    }

    fn drawable_entry(&self, key: NonZeroU64) -> &Drawable {
        self.drawables
            .entries
            .get(&key)
            .unwrap_or_else(|| panic!("drawable {key} was released"))
    }

    fn drawable_mut(&mut self, drawable: DrawableId) -> &mut Drawable {
        self.drawables
            .entries
            .get_mut(&drawable.key)
            .unwrap_or_else(|| panic!("drawable {drawable:?} was released"))
    }

    pub(crate) fn frame(&self, frame: FrameId) -> &Frame {
        let (drawable, index) = frame.0.unwrap_or_else(|| panic!("null frame"));
        &self.drawable(drawable).frames[usize::from(index)]
    }

    pub(crate) fn frame_mut(&mut self, frame: FrameId) -> &mut Frame {
        let (drawable, index) = frame.0.unwrap_or_else(|| panic!("null frame"));
        &mut self.drawable_mut(drawable).frames[usize::from(index)]
    }

    /// C: `AllocDrawable`: `count` empty frames, owned by the caller.
    pub(crate) fn alloc_drawable(&mut self, count: u16, flags: u8) -> DrawableId {
        self.drawables.next += 1;
        let id = NonZeroU64::new(self.drawables.next).unwrap_or_else(|| unreachable!());
        let drawable = DrawableId {
            key: id,
            frames: count,
        };
        self.trace.record(|| Event::Drawable(drawable.bits()));
        for index in 0..count {
            self.trace.record(|| Event::Frame {
                address: FrameId::new(drawable, index).bits(),
                owner: drawable.bits(),
                index,
            });
        }
        self.drawables.entries.insert(
            id,
            Drawable {
                flags,
                frames: vec![Frame::default(); usize::from(count)],
                leases: 1,
                owned: true,
            },
        );
        drawable
    }

    /// C: `request_drawable`.
    fn request_drawable(
        &mut self,
        count: u16,
        kind: FrameKind,
        flags: u8,
        width: i16,
        height: i16,
    ) -> DrawableId {
        let drawable = self.alloc_drawable(count, flags);
        for index in 0..usize::from(count) {
            let image = (kind == FrameKind::Ram && width > 0 && height > 0).then(|| {
                self.images.insert(Image::true_color(
                    i32::from(width),
                    i32::from(height),
                    flags & WANT_ALPHA != 0,
                ))
            });
            self.drawable_mut(drawable).frames[index] = Frame {
                kind,
                hot_spot: HotSpot::default(),
                bounds: Extent::new(width, height),
                image,
            };
        }
        drawable
    }

    /// C: `CreateDrawable`.
    pub(crate) fn create_drawable(
        &mut self,
        flags: u8,
        width: i16,
        height: i16,
        count: u16,
    ) -> DrawableId {
        self.request_drawable(count, FrameKind::Ram, flags & 15, width, height)
    }

    /// C: `CreateDisplay`: the screen as a one-frame drawable.
    pub(crate) fn create_display(&mut self, flags: u8) -> DrawableId {
        self.request_drawable(
            1,
            FrameKind::Screen,
            flags & 3,
            state::SCREEN_WIDTH as i16,
            state::SCREEN_HEIGHT as i16,
        )
    }

    /// Hold a drawable for a lease.
    pub(crate) fn retain_drawable(&mut self, drawable: DrawableId) {
        let entry = self
            .drawables
            .entries
            .get_mut(&drawable.key)
            .unwrap_or_else(|| panic!("frame belongs to an unowned drawable: {drawable:?}"));
        entry.leases += 1;
    }

    /// Let go of a lease; the last one queues the release of the drawable's
    /// images behind every draw queued before (C: `release_cel_data`).
    pub(crate) fn release_drawable(&mut self, drawable: DrawableId) {
        let entry = self.drawable_mut(drawable);
        entry.leases -= 1;
        if entry.leases != 0 {
            return;
        }
        let entry = self
            .drawables
            .entries
            .remove(&drawable.key)
            .unwrap_or_else(|| unreachable!());
        for image in entry.frames.into_iter().filter_map(|frame| frame.image) {
            self.enqueue(DrawCommand::ReleaseImage(image));
        }
    }

    pub(crate) fn retain_frame(&mut self, frame: FrameId) {
        if let Some(drawable) = frame.drawable() {
            self.retain_drawable(drawable);
        }
    }

    pub(crate) fn release_frame(&mut self, frame: FrameId) {
        if let Some(drawable) = frame.drawable() {
            self.release_drawable(drawable);
        }
    }

    /// C: `DestroyDrawable`: the owner's release, completed when its lease
    /// drops. Leases keep the frames.
    fn disown_drawable(&mut self, drawable: DrawableId) {
        self.trace.record(|| Event::DrawableFree(drawable.bits()));
        let entry = self.drawable_mut(drawable);
        assert!(entry.owned, "drawable {drawable:?} destroyed twice");
        entry.owned = false;
    }

    pub(crate) fn frame_image(&self, frame: FrameId) -> std::cell::Ref<'_, Image> {
        self.images.get(self.frame(frame).pixel_image())
    }

    pub(crate) fn frame_image_mut(&self, frame: FrameId) -> std::cell::RefMut<'_, Image> {
        let id = self.frame(frame).pixel_image();
        self.images.get_mut(id)
    }

    /// C: `RotateFrame`.
    pub(crate) fn rotate_frame(&mut self, frame: FrameId, angle: i32) -> DrawableId {
        let source = self.frame(frame).clone();
        let image = self.images.get(source.pixel_image()).rotated(angle);
        let bounds = image.extent;
        let drawable = self.request_drawable(1, FrameKind::Ram, WANT_PIXMAP, 0, 0);
        let image = self.images.insert(image);
        let rotated = &mut self.drawable_mut(drawable).frames[0];
        rotated.bounds = bounds;
        rotated.hot_spot = rotate_hotspot(source.hot_spot, source.bounds, bounds, angle);
        rotated.image = Some(image);
        drawable
    }

    /// C: `matching_frame`: a one-frame RAM drawable with the source's flags.
    fn matching_drawable(&mut self, frame: FrameId, width: i32, height: i32) -> DrawableId {
        let flags = frame
            .drawable()
            .map_or(0, |drawable| self.drawable(drawable).flags);
        self.create_drawable(flags, width as i16, height as i16, 1)
    }

    /// C: `CopyFrameRect`.
    pub(crate) fn copy_frame_rect(&mut self, frame: FrameId, area: Rect) -> DrawableId {
        let source = self.frame(frame).pixel_image().clone();
        let drawable = self.matching_drawable(
            frame,
            i32::from(area.extent.width),
            i32::from(area.extent.height),
        );
        let target = self.frame(FrameId::new(drawable, 0)).pixel_image().clone();
        super::image::copy_image_rect(&mut self.images, &source, area, &target, Point::default());
        drawable
    }

    /// C: `RescaleFrame`.
    pub(crate) fn rescale_frame(&mut self, frame: FrameId, width: i32, height: i32) -> DrawableId {
        let source = self.frame(frame).clone();
        let drawable = self.matching_drawable(frame, width, height);
        let target = FrameId::new(drawable, 0);
        self.frame_mut(target).hot_spot = HotSpot::new(
            (i32::from(source.hot_spot.x) * width / i32::from(source.bounds.width)) as i16,
            (i32::from(source.hot_spot.y) * height / i32::from(source.bounds.height)) as i16,
        );
        let target = self.frame(target).pixel_image().clone();
        let (from, mut to) = self.images.pair_mut(source.pixel_image(), &target);
        let mut extent = Extent::zero();
        let mut hot = HotSpot::default();
        rescale_nearest(
            from.canvas(),
            to.canvas_mut(),
            -1,
            HotSpot::default(),
            &mut extent,
            &mut hot,
        );
        drawable
    }
}

/// C: `RotateFrame`'s hot-spot rotation about the integer centre.
fn rotate_hotspot(hot: HotSpot, bounds: Extent, rotated: Extent, angle: i32) -> HotSpot {
    let radians = f64::from(angle) * std::f64::consts::PI / 180.0;
    let mut dx = f64::from(i32::from(hot.x) - i32::from(bounds.width) / 2);
    let mut dy = f64::from(i32::from(hot.y) - i32::from(bounds.height) / 2);
    let distance = (dx * dx + dy * dy).sqrt();
    if distance as i32 != 0 {
        let original = (-dy).atan2(dx);
        dx = (original + radians).cos() * distance;
        dy = -(original + radians).sin() * distance;
    }
    HotSpot::new(
        (i32::from(rotated.width) / 2 + dx as i32) as i16,
        (i32::from(rotated.height) / 2 + dy as i32) as i16,
    )
}

/// A held drawable of one renderer: its frames stay valid while any lease
/// is alive.
#[derive(Debug, PartialEq, Eq)]
pub struct DrawableLease {
    renderer: Renderer,
    drawable: DrawableId,
}

impl DrawableLease {
    /// Hold `drawable` of `renderer`; panics if it was released.
    pub fn retain(renderer: &Renderer, drawable: DrawableId) -> Self {
        renderer.with(|g| g.retain_drawable(drawable));
        Self::adopt(renderer, drawable)
    }

    /// Adopt the reference a new drawable starts with.
    fn adopt(renderer: &Renderer, drawable: DrawableId) -> Self {
        Self {
            renderer: renderer.clone(),
            drawable,
        }
    }

    pub fn drawable(&self) -> DrawableId {
        self.drawable
    }

    /// The renderer that owns this drawable.
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    pub fn frame_count(&self) -> u16 {
        self.drawable.frame_count()
    }

    /// The frame `index`, if the drawable has it.
    pub fn frame(&self, index: usize) -> Option<FrameId> {
        (index < usize::from(self.frame_count())).then(|| FrameId::new(self.drawable, index as u16))
    }

    /// The frame `index` modulo the frame count.
    pub fn wrapped_frame(&self, index: usize) -> FrameId {
        FrameId::new(
            self.drawable,
            (index % usize::from(self.frame_count())) as u16,
        )
    }

    pub fn context_frame(&self, index: usize) -> ContextFrame {
        self.context_frame_at(index)
            .unwrap_or_else(|| panic!("drawable frame index {index}"))
    }

    /// The frame `index` held, if the drawable has it.
    fn context_frame_at(&self, index: usize) -> Option<ContextFrame> {
        self.frame(index).map(|frame| ContextFrame {
            frame,
            _lease: Some(self.clone()),
        })
    }

    pub fn frame_rect(&self, index: usize) -> Rect {
        self.context_frame(index).rect()
    }

    pub fn set_hotspot(&self, index: usize, hot: HotSpot) {
        self.context_frame(index).replace_hotspot(hot);
    }

    pub fn owns_frame(&self, frame: FrameId) -> bool {
        self.frame_index(frame).is_some()
    }

    pub fn frame_index(&self, frame: FrameId) -> Option<usize> {
        (frame.drawable() == Some(self.drawable) && frame.index() < self.frame_count())
            .then(|| usize::from(frame.index()))
    }
}

impl Clone for DrawableLease {
    fn clone(&self) -> Self {
        Self::retain(&self.renderer, self.drawable)
    }
}

impl Drop for DrawableLease {
    fn drop(&mut self) {
        self.renderer.with(|g| g.release_drawable(self.drawable));
    }
}

/// Unique release authority for a loaded or generated drawable.
#[derive(Debug)]
pub struct LoadedDrawable {
    lease: Option<DrawableLease>,
}

impl LoadedDrawable {
    /// Adopt a drawable just created by the caller in `renderer`.
    pub(crate) fn adopt(renderer: &Renderer, drawable: DrawableId) -> Self {
        Self {
            lease: Some(DrawableLease::adopt(renderer, drawable)),
        }
    }

    pub fn drawable(&self) -> DrawableId {
        self.lease_ref().drawable
    }

    /// The renderer that owns this drawable.
    pub fn renderer(&self) -> &Renderer {
        &self.lease_ref().renderer
    }

    /// Whether no lease other than the owner's holds the drawable.
    pub fn is_exclusive(&self) -> bool {
        let drawable = self.drawable();
        self.renderer().with(|g| g.drawable(drawable).leases == 1)
    }

    fn lease_ref(&self) -> &DrawableLease {
        self.lease
            .as_ref()
            .unwrap_or_else(|| unreachable!("owner lease is held until drop"))
    }

    pub fn lease(&self) -> DrawableLease {
        self.lease_ref().clone()
    }

    /// The first frame (C: `CaptureDrawable`).
    pub fn first_frame(&self) -> FrameId {
        FrameId::new(self.lease_ref().drawable, 0)
    }

    /// Hand ownership to game state that names the drawable by its first
    /// frame (C: a `FRAME` field); [`Self::from_frame`] takes it back.
    pub fn into_frame(mut self) -> FrameId {
        let lease = self
            .lease
            .take()
            .unwrap_or_else(|| unreachable!("owner lease is held until drop"));
        let drawable = lease.drawable;
        // the owner's release moves to whoever calls `from_frame`
        lease.renderer.with(|g| g.retain_drawable(drawable));
        FrameId::new(drawable, 0)
    }

    /// Take back ownership handed out by [`Self::into_frame`]; the null
    /// frame owns nothing.
    pub fn from_frame(renderer: &Renderer, frame: FrameId) -> Option<Self> {
        frame
            .drawable()
            .map(|drawable| Self::adopt(renderer, drawable))
    }

    /// Load a graphics resource.
    pub fn load(
        renderer: &Renderer,
        content: &crate::resource::Content,
        resource: &std::ffi::CStr,
    ) -> Result<Self, crate::resource::AssetLoadError> {
        let resolved = content.require(resource, crate::resource::AssetKind::Graphic)?;
        let path = std::ffi::CString::new(resolved.descriptor)
            .map_err(|error| resolved.load_error(resource, error))?;
        Self::load_file(renderer, resolved.files, &path)
            .map_err(|error| resolved.load_error(resource, error))
    }

    /// Load an animation or image file.
    pub fn load_file(
        renderer: &Renderer,
        files: &crate::io::Dir,
        path: &std::ffi::CStr,
    ) -> Result<Self, crate::resource::FileError> {
        super::load::load_graphic_file(renderer, files, path)
    }

    /// C: `CreateDrawable`.
    pub fn create(
        renderer: &Renderer,
        flags: u8,
        width: i16,
        height: i16,
        count: u16,
    ) -> Option<Self> {
        let drawable = renderer.with(|g| g.create_drawable(flags, width, height, count));
        Some(Self::adopt(renderer, drawable))
    }

    /// C: `CreateDisplay`.
    pub fn display(renderer: &Renderer, flags: u8) -> Self {
        let drawable = renderer.with(|g| g.create_display(flags));
        Self::adopt(renderer, drawable)
    }

    /// C: `RotateFrame`.
    pub fn rotated(frame: &ContextFrame, angle: i32) -> Option<Self> {
        let source = frame.frame();
        let renderer = frame.lease_renderer()?;
        assert_ne!(frame.kind(), Some(FrameKind::Screen));
        let drawable = renderer.with(|g| g.rotate_frame(source, angle));
        Some(Self::adopt(renderer, drawable))
    }

    /// Rescale one pixel frame into a separate owner, preserving the source.
    /// Empty frames, invalid indices and dimensions outside native bounds return `None`.
    pub fn rescaled(&self, index: usize, width: i32, height: i32) -> Option<Self> {
        let (width, height) = (i16::try_from(width).ok()?, i16::try_from(height).ok()?);
        let frame = self.lease_ref().context_frame_at(index)?;
        let bounds = frame.rect().extent;
        if width <= 0 || height <= 0 || bounds.width <= 0 || bounds.height <= 0 {
            return None;
        }
        assert_ne!(frame.kind(), Some(FrameKind::Screen));
        let renderer = self.renderer();
        let drawable =
            renderer.with(|g| g.rescale_frame(frame.frame(), i32::from(width), i32::from(height)));
        Some(Self::adopt(renderer, drawable))
    }

    /// Copy an area relative to the context's clip into an independently owned drawable.
    /// An absent area copies the current clip; an empty intersection returns `None`.
    pub fn capture(context: &ContextLease, area: Option<Rect>) -> Option<Self> {
        context
            .copy_rect(area)
            .map(|drawable| Self::adopt(context.renderer(), drawable))
    }

    /// C: `CloneFrame`.
    pub fn clone_frame(frame: &ContextFrame) -> Option<Self> {
        let source = frame.frame();
        let renderer = frame.lease_renderer()?;
        assert_ne!(frame.kind(), Some(FrameKind::Screen));
        let drawable = renderer.with(|g| {
            let source_frame = g.frame(source);
            let (hot, bounds) = (source_frame.hot_spot, source_frame.bounds);
            let drawable = g.copy_frame_rect(
                source,
                Rect {
                    corner: Point::default(),
                    extent: bounds,
                },
            );
            g.frame_mut(FrameId::new(drawable, 0)).hot_spot = hot;
            drawable
        });
        Some(Self::adopt(renderer, drawable))
    }
}

impl Drop for LoadedDrawable {
    fn drop(&mut self) {
        if let Some(lease) = self.lease.take() {
            let drawable = lease.drawable;
            lease.renderer.with(|g| g.disown_drawable(drawable));
        }
    }
}

#[path = "context_frame.rs"]
mod held_frame;
pub use held_frame::ContextFrame;

/// Hold the distinct drawables of `frames` in `renderer`.
pub fn retain_frames(renderer: &Renderer, frames: &[FrameId]) -> Vec<DrawableLease> {
    let mut drawables: Vec<DrawableId> =
        frames.iter().filter_map(|frame| frame.drawable()).collect();
    drawables.sort_unstable();
    drawables.dedup();
    drawables
        .into_iter()
        .map(|drawable| DrawableLease::retain(renderer, drawable))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::geometry::Color;
    use super::*;

    #[test]
    fn queued_capture_keeps_its_destination_until_the_ordered_copy_finishes() {
        use super::super::dcq::Screen;
        use std::{cell::RefCell, rc::Rc};

        let renderer = Renderer::new();
        renderer.init_headless(state::VideoMode::default());
        let display = LoadedDrawable::display(&renderer, 0);
        let owner = super::super::context::LoadedContext::create(&renderer, c"retained capture");
        let context = owner.lease();
        context.set_frame(display.lease().context_frame(0));
        let expected = Color::rgb(31, 67, 99);
        renderer.draw_on_screen(Screen::Main, |canvas| {
            canvas.set_pixel(
                3,
                4,
                canvas.map_rgba(expected.r, expected.g, expected.b, 255),
            );
        });
        renderer.batch();
        let captured = LoadedDrawable::capture(&context, Some(Rect::new(3, 4, 1, 1)))
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let before = renderer.with(|g| g.images.len());
        let image = renderer.with(|g| g.frame(captured.first_frame()).pixel_image().downgrade());
        let actual = Rc::new(RefCell::new(None));
        let observed = actual.clone();
        let reader = renderer.clone();
        renderer.callback(move || {
            let image = image
                .upgrade()
                .unwrap_or_else(|| panic!("queued capture destination retired"));
            let pixel = reader.with(|g| g.images.get(&image).canvas().color_at(0, 0));
            *observed.borrow_mut() = Some(pixel);
        });
        drop(captured);
        drop(context);
        drop(owner);
        drop(display);
        assert_eq!(renderer.with(|g| g.images.len()), before);
        assert_eq!(*actual.borrow(), None);
        renderer.reset_batch();
        renderer.flush_ex(true);
        assert_eq!(*actual.borrow(), Some(expected));
        assert_eq!(renderer.with(|g| g.images.len()), before - 1);
        renderer.uninit_headless();
    }

    #[test]
    fn released_owner_images_hold_a_queue_slot_until_drained() {
        let renderer = Renderer::new();
        renderer.init_headless(state::VideoMode::default());
        let owner = LoadedDrawable::create(&renderer, 0, 2, 2, 1)
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let image = renderer.with(|g| g.frame(owner.first_frame()).pixel_image().downgrade());
        let queued = renderer.with(|g| g.queue.visible());
        drop(owner);
        assert_eq!(renderer.with(|g| g.queue.visible()), queued + 1);
        assert!(image.upgrade().is_some());
        renderer.flush_ex(true);
        assert_eq!(renderer.with(|g| g.queue.visible()), 0);
        assert!(image.upgrade().is_none());
        renderer.uninit_headless();
    }

    #[test]
    fn frame_hotspot_and_bounds_preserve_signed_coordinates() {
        let renderer = Renderer::new();
        let owner = LoadedDrawable::create(&renderer, 0, 7, 5, 1)
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let frame = owner.first_frame();
        assert_eq!(
            frame.set_hot_spot(&renderer, HotSpot::new(-2, 3)),
            HotSpot::default()
        );
        assert_eq!(frame.rect(&renderer), Some(Rect::new(2, -3, 7, 5)));
        assert_eq!(FrameId::NULL.rect(&renderer), None);
    }

    #[test]
    fn frame_bits_reject_a_released_drawable() {
        let renderer = Renderer::new();
        let owner = LoadedDrawable::create(&renderer, 0, 1, 1, 3)
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let bits = owner.first_frame().bits();
        drop(owner);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            FrameId::from_bits(&renderer, bits)
        }))
        .is_err());
    }

    #[test]
    fn rotation_truncates_hotspot_after_rotating_about_integer_center() {
        let bounds = Extent::new(8, 6);
        let hot = rotate_hotspot(HotSpot::new(6, 3), bounds, Extent::new(6, 8), 90);
        assert_eq!((hot.x, hot.y), (3, 2));
        let center = rotate_hotspot(HotSpot::new(4, 3), bounds, bounds, 123);
        assert_eq!((center.x, center.y), (4, 3));
    }

    #[test]
    fn frame_indexing_wraps_like_pixmap_c() {
        let renderer = Renderer::new();
        let owner = LoadedDrawable::create(&renderer, 0, 1, 1, 3)
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let first = owner.first_frame();
        assert_eq!(first.count(), 3);
        assert_eq!(first.at(4).index(), 1);
        assert_eq!(first.previous().index(), 2);
        assert_eq!(first.at(2).next().index(), 0);
        assert_eq!(first.relative(-4).index(), 2);
        assert_eq!(first.relative(5).index(), 2);
        assert_eq!(first.at(1).equal_index(first.at(2)).index(), 2);
        assert!(FrameId::NULL.next().is_null());
        assert_eq!(
            FrameId::from_bits(&renderer, first.at(2).bits()),
            first.at(2)
        );
        assert_eq!(FrameId::from_bits(&renderer, 0), FrameId::NULL);
    }

    #[test]
    fn owner_release_keeps_leased_frames_until_the_last_lease_drops() {
        let renderer = Renderer::new();
        let owner = LoadedDrawable::create(&renderer, 0, 4, 4, 2)
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let drawable = owner.drawable();
        let lease = owner.lease();
        let frame = lease.context_frame(1);
        frame.replace_hotspot(HotSpot::new(-12, 7));
        drop(owner);
        assert_eq!(lease.frame_rect(1), Rect::new(12, -7, 4, 4));
        drop(lease);
        assert_eq!(frame.next_frame().index(), 0);
        drop(frame);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            DrawableLease::retain(&renderer, drawable)
        }))
        .is_err());
    }
}
