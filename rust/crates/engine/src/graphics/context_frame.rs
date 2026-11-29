//! A held frame: the frame of a drawable and the lease that keeps it
//! alive in its renderer.
use super::{state, DrawableLease, FrameId, FrameKind, Graphics, Renderer};
use crate::graphics::geometry::{Color, HotSpot, Point, Rect};

/// A held frame (or the null frame) for drawing.
#[derive(Clone, Debug, Default)]
pub struct ContextFrame {
    pub(super) frame: FrameId,
    pub(super) _lease: Option<DrawableLease>,
}

impl PartialEq for ContextFrame {
    fn eq(&self, other: &Self) -> bool {
        self.frame == other.frame
    }
}

impl ContextFrame {
    /// Hold `frame`'s drawable; panics if it was released.
    pub fn retain(frame: FrameId) -> Self {
        Self::retain_in(&state::thread_renderer(), frame)
    }

    /// Hold `frame`'s drawable in `renderer`; panics if it was released.
    pub(crate) fn retain_in(renderer: &Renderer, frame: FrameId) -> Self {
        Self {
            frame,
            _lease: frame
                .drawable()
                .map(|drawable| DrawableLease::retain_in(renderer, drawable)),
        }
    }

    pub fn frame(&self) -> FrameId {
        self.frame
    }

    pub fn is_null(&self) -> bool {
        self.frame.is_null()
    }

    pub fn same_frame(&self, other: &Self) -> bool {
        self.frame == other.frame
    }

    /// The renderer holding the frame; `None` for the null frame.
    pub(crate) fn lease_renderer(&self) -> Option<&Renderer> {
        self._lease.as_ref().map(DrawableLease::renderer)
    }

    /// Run `step` on the frame's renderer; panics for the null frame.
    fn with_state<R>(&self, step: impl FnOnce(&mut Graphics) -> R) -> R {
        self.lease_renderer()
            .unwrap_or_else(|| panic!("absent frame has no allocation"))
            .with(step)
    }

    /// The next frame, wrapping (C: `IncFrameIndex`).
    pub fn next_frame(&self) -> Self {
        if self.frame.is_null() {
            return self.clone();
        }
        self.with_frame(self.frame.next_of(self.frame_count()))
    }

    /// The frame `index` modulo the frame count.
    pub fn wrapped_frame(&self, index: u16) -> Self {
        assert!(!self.frame.is_null(), "absent frame has no allocation");
        self.with_frame(self.frame.at_of(index, self.frame_count()))
    }

    /// The frame `index`; panics past the frame count.
    pub fn indexed_frame(&self, index: usize) -> Self {
        assert!(!self.frame.is_null(), "absent frame has no allocation");
        let count = self.frame_count();
        assert!(index < usize::from(count), "drawable frame index {index}");
        self.with_frame(self.frame.at_of(index as u16, count))
    }

    /// The frame offset by `offset`, wrapping (C: `SetRelFrameIndex`).
    pub fn relative_frame(&self, offset: i16) -> Self {
        if self.frame.is_null() {
            return self.clone();
        }
        self.with_frame(self.frame.relative_of(offset, self.frame_count()))
    }

    fn with_frame(&self, frame: FrameId) -> Self {
        Self {
            frame,
            _lease: self._lease.clone(),
        }
    }

    pub fn rect(&self) -> Rect {
        assert!(!self.frame.is_null(), "absent frame has no bounds");
        self.with_state(|g| g.frame(self.frame).rect())
    }

    /// The frame's kind; `None` for the null frame.
    pub fn kind(&self) -> Option<FrameKind> {
        self.lease_renderer()
            .map(|renderer| renderer.with(|g| g.frame(self.frame).kind))
    }

    pub fn frame_count(&self) -> u16 {
        self._lease.as_ref().map_or(0, DrawableLease::frame_count)
    }

    pub fn index(&self) -> u16 {
        self.frame.index()
    }

    pub fn replace_hotspot(&self, hotspot: HotSpot) -> HotSpot {
        if self.frame.is_null() {
            return HotSpot::default();
        }
        self.with_state(|g| std::mem::replace(&mut g.frame_mut(self.frame).hot_spot, hotspot))
    }

    /// Read a frame-local pixel without applying its hotspot. Flush pending drawing first.
    pub fn pixel(&self, point: Point) -> Color {
        let extent = self.rect().extent;
        assert!(
            point.x >= 0 && point.y >= 0 && point.x < extent.width && point.y < extent.height,
            "frame pixel is outside its extent"
        );
        self.with_state(|g| {
            g.frame_image(self.frame)
                .canvas()
                .color_at(i32::from(point.x), i32::from(point.y))
        })
    }

    /// Read the normal canvas alpha mask, ignoring its hotspot and draw mode.
    pub fn alpha_occupancy(&self) -> Option<Vec<u8>> {
        if self.frame.is_null() {
            return None;
        }
        self.with_state(|g| {
            let frame = g.frame(self.frame);
            let (width, height) = (frame.bounds.width, frame.bounds.height);
            let image = frame.image.as_ref()?;
            if width <= 0 || height <= 0 {
                return None;
            }
            let image = g.images.get(image);
            let canvas = image.canvas();
            let mut occupancy = Vec::with_capacity(width as usize * height as usize);
            for y in 0..i32::from(height) {
                for x in 0..i32::from(width) {
                    occupancy.push(u8::from(canvas.color_at(x, y).a != 0));
                }
            }
            Some(occupancy)
        })
    }

    /// C: `SetFrameTransparentColor`.
    pub fn transparent_color(&self, color: Color) {
        self.with_state(|g| g.frame_image_mut(self.frame).set_transparent_color(color));
    }

    fn checked_count(pixels: usize, width: i32, height: i32) {
        let count = usize::try_from(width)
            .unwrap_or_else(|_| panic!("negative pixel width: {width}"))
            .checked_mul(
                usize::try_from(height)
                    .unwrap_or_else(|_| panic!("negative pixel height: {height}")),
            )
            .unwrap_or_else(|| panic!("pixel buffer size overflow"));
        assert!(
            pixels >= count,
            "pixel buffer is shorter than its stride and height"
        );
    }

    /// C: `ReadFramePixelColors`.
    pub fn read_colors(&self, pixels: &mut [Color], width: i32, height: i32) {
        Self::checked_count(pixels.len(), width, height);
        self.with_state(|g| {
            g.frame_image(self.frame)
                .canvas()
                .read_colors(pixels, width, height)
        });
    }

    /// C: `WriteFramePixelColors`.
    pub fn write_colors(&self, pixels: &[Color], width: i32, height: i32) {
        Self::checked_count(pixels.len(), width, height);
        self.with_state(|g| {
            g.frame_image_mut(self.frame)
                .canvas_mut()
                .write_colors(pixels, width, height)
        });
    }

    /// C: `ReadFramePixelIndexes`.
    pub fn read_indexes(&self, pixels: &mut [u8], width: i32, height: i32) {
        Self::checked_count(pixels.len(), width, height);
        self.with_state(|g| {
            g.frame_image(self.frame)
                .canvas()
                .read_indexes(pixels, width, height)
        });
    }

    /// C: `WriteFramePixelIndexes`.
    pub fn write_indexes(&self, pixels: &[u8], width: i32, height: i32) {
        Self::checked_count(pixels.len(), width, height);
        self.with_state(|g| {
            g.frame_image_mut(self.frame)
                .canvas_mut()
                .write_indexes(pixels, width, height)
        });
    }
}
