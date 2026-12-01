//! Graphics contexts, ported from context.c (GPL-2.0-or-later).
//!
//! A context holds the drawing state (colours, draw mode, target frame,
//! font, clip). Every drawing names the context it draws through; nothing
//! is selected. A context lives while its owner ([`LoadedContext`]) or a
//! lease holds it; both keep the renderer that created the context.
use super::batch::NativeBatch;
use super::dcq::{DrawCommand, Screen};
use super::drawable::{ContextFrame, DrawableId, FrameId, FrameKind};
use super::font::{FontId, FontLease};
use super::geometry::{Color, DrawMode, Extent, Line, Point, Rect, TextAlign};
use super::image::{self, Image, ImageRef};
use super::renderer::Renderer;
use super::state::{self, Graphics};
use std::ffi::CStr;
use std::num::NonZeroU64;

const FORE: Color = Color::rgba(255, 255, 255, 255);
const BACK: Color = Color::rgba(0, 0, 0, 255);
const MODE: DrawMode = DrawMode::new(0, 255);

/// C: `FBK_DIRTY` and `FBK_IMAGE`.
const BACKING_DIRTY: u16 = 1;
const BACKING_IMAGE: u16 = 2;
/// C: `CONTEXT_DESC`.
#[derive(Debug)]
pub struct Context {
    pub(crate) fg_color: Color,
    pub(crate) bg_color: Color,
    pub(crate) mode: DrawMode,
    pub(crate) fg_frame: FrameId,
    pub(crate) font: Option<FontId>,
    pub(crate) clip: Rect,
    font_effect: FrameId,
    pub(crate) font_backing: Option<ImageRef>,
    backing_flags: u16,
    #[cfg(feature = "debug-process")]
    name: &'static CStr,
    // What the lease API holds for this context (its frame, font and font
    // effect), released when the context goes.
    held_target: FrameId,
    held_font: Option<FontId>,
    held_effect: FrameId,
    leases: u32,
}

/// A copyable name for a context (C: `CONTEXT`). Names are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContextId(NonZeroU64);

impl ContextId {
    pub fn bits(self) -> usize {
        self.0.get() as usize
    }
}

/// The context registry.
#[derive(Debug, Default)]
pub(crate) struct Contexts {
    entries: std::collections::HashMap<NonZeroU64, Context>,
    /// Live contexts in creation order (C: the debug context list).
    order: Vec<ContextId>,
    next: u64,
}

#[path = "context_store.rs"]
mod store;

/// A held context of one renderer; every operation draws through it.
#[derive(Debug, PartialEq, Eq)]
pub struct ContextLease {
    renderer: Renderer,
    context: ContextId,
}

impl Clone for ContextLease {
    fn clone(&self) -> Self {
        self.renderer
            .with(|g| g.context_mut(self.context).leases += 1);
        Self {
            renderer: self.renderer.clone(),
            context: self.context,
        }
    }
}

impl Drop for ContextLease {
    fn drop(&mut self) {
        self.renderer.with(|g| g.release_context(self.context));
    }
}

/// Unique release authority for a context retained by drawing leases.
#[derive(Debug)]
pub struct LoadedContext {
    context: Option<ContextLease>,
}

impl LoadedContext {
    pub fn create(renderer: &Renderer, name: &'static CStr) -> Self {
        let context = renderer.with(|g| g.create_context(name));
        Self {
            context: Some(ContextLease {
                renderer: renderer.clone(),
                context,
            }),
        }
    }

    fn owner_lease(&self) -> &ContextLease {
        self.context
            .as_ref()
            .unwrap_or_else(|| unreachable!("owner lease is held until drop"))
    }

    pub fn lease(&self) -> ContextLease {
        self.owner_lease().clone()
    }

    pub fn context(&self) -> ContextId {
        self.owner_lease().context
    }

    /// Hand ownership to game state that names the context by id (C: a
    /// `CONTEXT` field); [`Self::from_id`] takes it back.
    pub fn into_id(mut self) -> ContextId {
        let lease = self
            .context
            .take()
            .unwrap_or_else(|| unreachable!("owner lease is held until drop"));
        let context = lease.context;
        // the owner's reference moves to whoever calls `from_id`
        lease.renderer.with(|g| g.retain_context(context));
        context
    }

    /// Take back ownership handed out by [`Self::into_id`] in `renderer`.
    pub fn from_id(renderer: &Renderer, context: ContextId) -> Self {
        Self {
            context: Some(ContextLease {
                renderer: renderer.clone(),
                context,
            }),
        }
    }
}

/// Undoes a scoped change when dropped.
struct Restore<F: FnMut()>(F);
impl<F: FnMut()> Drop for Restore<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Ends a batch begun by [`ContextLease::batch`].
#[derive(Debug)]
pub struct BatchGuard(Renderer);
impl Drop for BatchGuard {
    fn drop(&mut self) {
        self.0.unbatch();
    }
}

/// Restarts a batch paused by [`ContextLease::pause_batch`].
#[derive(Debug)]
pub struct BatchPause(Renderer);
impl Drop for BatchPause {
    fn drop(&mut self) {
        self.0.batch();
    }
}

impl ContextLease {
    /// Hold a live context of `renderer`.
    pub fn retain(renderer: &Renderer, context: ContextId) -> Self {
        renderer.with(|g| g.retain_context(context));
        Self {
            renderer: renderer.clone(),
            context,
        }
    }

    pub fn context(&self) -> ContextId {
        self.context
    }

    /// The renderer that owns this context.
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Hold a context the game state names; panics when it is absent.
    pub fn require(renderer: &Renderer, context: Option<ContextId>) -> Self {
        Self::retain(
            renderer,
            context.unwrap_or_else(|| panic!("required context is absent")),
        )
    }

    /// Run `step` on this context's renderer state.
    fn in_context<R>(&self, step: impl FnOnce(&mut Graphics, ContextId) -> R) -> R {
        let context = self.context;
        self.renderer.with(|g| step(g, context))
    }

    pub fn fade_screen(&self, kind: u32, interval: i16) -> u32 {
        self.renderer.fade_screen(kind, interval)
    }

    pub fn finish_color_transforms(&self) {
        self.renderer.flush_color_xforms();
    }

    /// C: `SetTransitionSource`: copy the screen (or an area grown by two
    /// pixels) to the transition screen, under this context's clip.
    pub fn transition_source(&self, rect: Option<Rect>) {
        let rect = rect.map(super::screen::transition_area);
        self.in_context(|g, context| {
            g.enqueue_copy(context, rect, Screen::Main, Screen::Transition);
        });
    }

    pub fn transition(&self, input: &crate::input::InputSession, rect: Option<Rect>) {
        self.renderer.screen_transition(input, rect);
    }

    pub fn scale_mode(&self, mode: i32) {
        self.renderer.set_graphic_scale_mode(mode);
    }

    pub fn highlight(&self, rect: Rect) -> super::highlight::Highlight {
        super::highlight::Highlight::new(self.clone(), rect)
    }

    /// Hold this context's target frame.
    pub fn target(&self) -> ContextFrame {
        let frame = self.renderer.with(|g| g.context(self.context).fg_frame);
        ContextFrame::retain(&self.renderer, frame)
    }

    pub fn batch(&self) -> BatchGuard {
        self.renderer.batch();
        BatchGuard(self.renderer.clone())
    }

    pub fn with_batch<R>(&self, draw: impl FnOnce() -> R) -> R {
        let _batch = self.batch();
        draw()
    }

    /// C: `TFB_GetBatchDepth`.
    pub fn batch_depth(&self) -> i32 {
        self.renderer.require_initialized("batch observation");
        self.renderer.batch_depth()
    }

    /// Apply exactly `levels` batch corrections: positive ends batches,
    /// negative begins them.
    pub fn correct_batch_by(&self, levels: i32) {
        self.renderer.correct_batch_by(levels);
    }

    /// Replay the queue without presenting, then present unconditionally
    /// (`TFB_FlushGraphicsEx(1)` then `TFB_SwapBuffers(TFB_REDRAW_FADING)`).
    pub fn present_retained(&self) {
        self.renderer.require_initialized("presentation");
        self.renderer.flush_ex(true);
        self.renderer.swap_buffers(super::present::Redraw::Fading);
    }

    pub fn pause_batch(&self) -> BatchPause {
        self.renderer.unbatch();
        BatchPause(self.renderer.clone())
    }

    pub fn with_text_state<R>(&self, draw: impl FnOnce() -> R) -> R {
        self.with_text_mode(None, draw)
    }

    fn with_text_mode<R>(&self, mode: Option<DrawMode>, draw: impl FnOnce() -> R) -> R {
        let (font, color, previous_mode) = self.in_context(|g, context| {
            let held = g.context(context);
            let saved = (held.font, held.fg_color, held.mode);
            if let Some(font) = saved.0 {
                g.retain_font(font);
            }
            if let Some(mode) = mode {
                g.set_draw_mode(context, mode);
            }
            saved
        });
        let _restore = Restore(move || {
            self.in_context(|g, context| {
                let previous = g.hold_font(context, font);
                g.set_context_font(context, font);
                g.release_held_font(previous);
                g.release_held_font(font);
                g.set_foreground(context, color);
                if mode.is_some() {
                    g.set_draw_mode(context, previous_mode);
                }
            });
        });
        draw()
    }

    pub fn set_background(&self, color: Color) {
        self.background(color);
    }

    /// C: `SetContextBackGroundColor`; returns the previous colour.
    pub fn background(&self, color: Color) -> Color {
        self.in_context(|g, context| g.set_background(context, color))
    }

    pub fn foreground(&self) -> Color {
        self.renderer.with(|g| g.context(self.context).fg_color)
    }

    pub fn set_foreground(&self, color: Color) {
        self.replace_foreground(color);
    }

    /// C: `SetContextForeGroundColor`; returns the previous colour.
    pub fn replace_foreground(&self, color: Color) -> Color {
        self.in_context(|g, context| g.set_foreground(context, color))
    }

    pub fn draw_mode(&self) -> DrawMode {
        self.renderer.with(|g| g.context(self.context).mode)
    }

    pub fn set_draw_mode(&self, mode: DrawMode) -> DrawMode {
        self.in_context(|g, context| g.set_draw_mode(context, mode))
    }

    /// Make `target` this context's frame and hold it.
    pub fn set_frame(&self, target: ContextFrame) {
        self.in_context(|g, context| {
            g.set_context_fg_frame(context, target.frame());
            let previous = g.hold_target(context, target.frame());
            g.release_held_frame(previous);
        });
    }

    pub fn set_clip(&self, rect: Rect) {
        self.in_context(|g, context| g.set_clip(context, Some(rect)));
    }

    /// C: `SetContextClipRect`, where `None` clears the clip.
    pub fn set_clip_or_clear(&self, rect: Option<Rect>) {
        self.in_context(|g, context| g.set_clip(context, rect));
    }

    fn clip_snapshot(&self) -> (Rect, bool) {
        self.in_context(|g, context| g.clip(context))
    }

    pub fn clip_rect(&self) -> Rect {
        self.clip_snapshot().0
    }

    pub fn clear_clip(&self) {
        self.set_clip_or_clear(None);
    }

    fn restore_clip(&self, previous: (Rect, bool)) -> impl Drop + '_ {
        Restore(move || self.set_clip_or_clear(previous.1.then_some(previous.0)))
    }

    pub fn with_clip<R>(&self, clip: Rect, draw: impl FnOnce() -> R) -> R {
        let _restore = self.restore_clip(self.clip_snapshot());
        self.set_clip(clip);
        draw()
    }

    pub fn with_unclipped<R>(&self, draw: impl FnOnce() -> R) -> R {
        let _restore = self.restore_clip(self.clip_snapshot());
        self.clear_clip();
        draw()
    }

    pub fn with_origin<R>(&self, origin: Point, draw: impl FnOnce() -> R) -> R {
        let frame = self.target();
        let previous = frame.replace_hotspot(origin);
        let _restore = Restore(move || {
            frame.replace_hotspot(previous);
        });
        draw()
    }

    pub fn with_frame<R>(&self, target: ContextFrame, draw: impl FnOnce() -> R) -> R {
        let previous = self.target();
        let _restore = Restore(move || self.set_frame(previous.clone()));
        self.set_frame(target);
        draw()
    }

    pub fn with_draw_mode<R>(&self, mode: DrawMode, draw: impl FnOnce() -> R) -> R {
        let previous = self.set_draw_mode(mode);
        let _restore = Restore(move || {
            self.set_draw_mode(previous);
        });
        draw()
    }

    pub fn with_scale<R>(&self, mode: i32, scale: i32, draw: impl FnOnce() -> R) -> R {
        let previous = (
            self.renderer.set_graphic_scale_mode(mode),
            self.renderer.set_graphic_scale(scale),
        );
        let _restore = Restore(move || {
            self.renderer.set_graphic_scale_mode(previous.0);
            self.renderer.set_graphic_scale(previous.1);
        });
        draw()
    }

    pub fn system_rect(&self, rect: Option<Rect>) {
        self.renderer.set_system_rect(rect);
    }

    pub fn screen_dimensions(&self) -> (i32, i32) {
        state::screen_dimensions()
    }

    /// C: `LoadIntoExtraScreen` of `rect`, under this context's clip.
    pub fn save_screen_region(&self, rect: Rect) {
        self.in_context(|g, context| {
            g.enqueue_copy(context, Some(rect), Screen::Main, Screen::Extra);
        });
    }

    /// C: `DrawFromExtraScreen` of `rect`, under this context's clip.
    pub fn restore_screen_region(&self, rect: Rect) {
        self.in_context(|g, context| {
            g.enqueue_copy(context, Some(rect), Screen::Extra, Screen::Main);
        });
    }

    pub fn draw_line(&self, color: Color, first: Point, second: Point) {
        self.in_context(|g, context| {
            g.set_foreground(context, color);
            g.draw_line(context, Line { first, second });
        });
    }

    /// Whether any of the line is inside `clip`.
    pub fn line_visible(&self, clip: Rect, first: Point, second: Point) -> bool {
        let mut line = super::bbox::BresenhamLine {
            first,
            second,
            abs_delta_x: 0,
            abs_delta_y: 0,
            error_term: 0,
            end_points_exchanged: false,
            intersect_code: 0,
        };
        super::bbox::clip_line(clip, &mut line) != 0
    }

    pub fn draw_point(&self, color: Color, point: Point) {
        self.in_context(|g, context| {
            g.set_foreground(context, color);
            g.draw_point(context, point);
        });
    }

    pub fn draw_rectangle(&self, color: Color, rect: Rect) {
        self.in_context(|g, context| {
            g.set_foreground(context, color);
            g.draw_rectangle(context, rect);
        });
    }

    pub fn fill_rectangle(&self, color: Color, rect: Rect) {
        self.in_context(|g, context| {
            g.set_foreground(context, color);
            g.draw_filled_rectangle(context, rect);
        });
    }

    pub fn draw_stamp(&self, source: &ContextFrame, origin: Point) {
        self.in_context(|g, context| g.draw_stamp(context, source.frame(), origin));
    }

    /// C: `DrawStamp` of a frame named by id.
    pub fn stamp_frame(&self, frame: FrameId, origin: Point) {
        self.in_context(|g, context| g.draw_stamp(context, frame, origin));
    }

    pub fn draw_scaled_stamp(&self, source: &ContextFrame, origin: Point, scale: i32, mode: i32) {
        assert!((1..=3).contains(&mode), "graphic scale mode {mode}");
        self.in_context(|g, context| {
            let previous_mode = std::mem::replace(&mut g.scale_mode, mode);
            let previous_scale = std::mem::replace(
                &mut g.scale,
                if scale == 0 {
                    state::GSCALE_IDENTITY
                } else {
                    scale
                },
            );
            g.draw_stamp(context, source.frame(), origin);
            g.scale = previous_scale;
            g.scale_mode = previous_mode;
        });
    }

    pub fn draw_filled_stamp(&self, source: &ContextFrame, origin: Point, color: Color) {
        self.in_context(|g, context| {
            g.set_foreground(context, color);
            g.draw_filled_stamp(context, source.frame(), origin);
        });
    }

    pub fn draw_filled_stamp_preserving_color(
        &self,
        source: &ContextFrame,
        origin: Point,
        color: Color,
    ) {
        self.in_context(|g, context| {
            let previous = g.set_foreground(context, color);
            g.draw_filled_stamp(context, source.frame(), origin);
            g.set_foreground(context, previous);
        });
    }

    pub fn draw_shadowed_box(&self, rect: Rect, background: Color, dark: Color, medium: Color) {
        self.in_context(|g, context| {
            g.draw_shadowed_box(context, rect, (background, dark, medium))
        });
    }

    pub fn clear(&self) {
        self.in_context(Graphics::clear_drawable);
    }

    pub fn flush(&self) {
        self.renderer.wait_for_signal();
    }

    /// Execute committed drawing without presenting a frame.
    pub fn drain(&self) {
        self.with_batch(|| self.flush());
    }

    pub fn replace_font(&self, font: Option<FontLease>) {
        let font = font.as_ref().map(FontLease::font);
        self.in_context(|g, context| {
            let previous = g.hold_font(context, font);
            g.set_context_font(context, font);
            g.release_held_font(previous);
        });
    }

    pub fn set_font(&self, font: &FontLease) {
        self.replace_font(Some(font.clone()));
    }

    pub fn font_lease(&self) -> Option<FontLease> {
        self.renderer
            .with(|g| g.context(self.context).font)
            .map(|font| FontLease::held(&self.renderer, font))
    }

    pub fn font_effect(&self) -> ContextFrame {
        let effect = self.renderer.with(|g| g.context(self.context).font_effect);
        ContextFrame::retain(&self.renderer, effect)
    }

    pub fn set_font_effect(&self, effect: ContextFrame) {
        self.in_context(|g, context| {
            let previous = g.hold_effect(context, effect.frame());
            g.set_font_effect(context, effect.frame());
            g.release_held_frame(previous);
        });
    }

    pub fn with_font_effect<R>(
        &self,
        effect: Option<&ContextFrame>,
        draw: impl FnOnce() -> R,
    ) -> R {
        let previous = self.font_effect();
        self.set_font_effect(effect.cloned().unwrap_or_default());
        let _restore = Restore(move || self.set_font_effect(previous.clone()));
        draw()
    }

    pub fn draw_text(
        &self,
        font: &FontLease,
        string: &[u8],
        baseline: Point,
        align: TextAlign,
        color: Color,
    ) {
        self.draw_text_bounded(font, string, baseline, align, color, u16::MAX);
    }

    pub fn draw_text_bounded(
        &self,
        font: &FontLease,
        string: &[u8],
        baseline: Point,
        align: TextAlign,
        color: Color,
        characters: u16,
    ) {
        self.in_context(|g, context| {
            let previous = g.hold_font(context, Some(font.font()));
            g.release_held_font(previous);
            g.set_context_font(context, Some(font.font()));
            g.set_foreground(context, color);
            g.draw_text(
                context,
                super::font::Text {
                    baseline,
                    bytes: string,
                    align,
                    char_count: characters,
                },
            );
        });
    }

    pub fn draw_traced_text(
        &self,
        font: &FontLease,
        string: &[u8],
        baseline: Point,
        align: TextAlign,
        color: Color,
        trace: Color,
    ) {
        self.in_context(|g, context| {
            let previous = g.hold_font(context, Some(font.font()));
            g.release_held_font(previous);
            g.set_context_font(context, Some(font.font()));
            g.draw_traced_text(
                context,
                super::font::Text::new(baseline, string, align),
                color,
                trace,
            );
        });
    }

    pub fn draw_text_alpha(
        &self,
        font: &FontLease,
        string: &[u8],
        baseline: Point,
        align: TextAlign,
        color: Color,
    ) {
        self.with_text_mode(
            Some(DrawMode::new(
                super::canvas::raster::DRAW_ALPHA,
                i16::from(color.a),
            )),
            || self.draw_text(font, string, baseline, align, color),
        );
    }

    pub fn draw_primitives(&self, batch: &mut NativeBatch, scale: i32) {
        self.submit_batch(batch, Some(scale));
    }

    pub fn draw_preserving_scale(&self, batch: &mut NativeBatch) {
        self.submit_batch(batch, None);
    }

    fn submit_batch(&self, batch: &NativeBatch, scale: Option<i32>) {
        self.in_context(|g, context| {
            if let Some(scale) = scale {
                g.scale = if scale == 0 {
                    state::GSCALE_IDENTITY
                } else {
                    scale
                };
            }
            g.draw_batch(context, batch.drawn(), false);
            if scale.is_some() {
                g.scale = state::GSCALE_IDENTITY;
            }
        });
    }

    /// Copy an area relative to the clip into a new drawable (C:
    /// `CopyContextRect`).
    pub(crate) fn copy_rect(&self, area: Option<Rect>) -> Option<DrawableId> {
        self.in_context(|g, context| g.copy_context_rect(context, area))
    }

    #[cfg(feature = "debug-process")]
    pub fn diagnostic_contexts(&self) -> Vec<Self> {
        self.renderer
            .with(|g| g.contexts.order.clone())
            .into_iter()
            .map(|context| Self::retain(&self.renderer, context))
            .collect()
    }

    #[cfg(feature = "debug-process")]
    pub fn diagnostic_name(&self) -> std::ffi::CString {
        self.renderer
            .with(|g| g.context(self.context).name.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_owners_release_once_and_leases_keep_each_context_alive() {
        let renderer = Renderer::new();
        let first = LoadedContext::create(&renderer, c"first-owned-context");
        let second = LoadedContext::create(&renderer, c"second-owned-context");
        let first_lease = first.lease();
        let first_ref = first.context();
        drop(first);
        drop(ContextLease::retain(&renderer, first_ref));
        drop(first_lease);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ContextLease::retain(
                &renderer, first_ref
            )))
            .is_err()
        );
        let second_ref = second.context();
        let second_lease = second.lease();
        drop(second);
        assert_eq!(second_lease.context(), second_ref);
        drop(second_lease);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ContextLease::retain(
                &renderer, second_ref
            )))
            .is_err()
        );
    }

    /// #961: a lease outliving its context's owner keeps the context
    /// drawable, by the lease and by the id it names.
    #[test]
    fn a_retained_context_keeps_drawing_after_its_owner_releases_it() {
        let renderer = Renderer::new();
        let owner = LoadedContext::create(&renderer, c"retired-owner");
        let lease = owner.lease();
        let id = owner.context();
        drop(owner);
        let frame = LoadedDrawable::create(&renderer, 0, 2, 2, 1)
            .unwrap_or_else(|| panic!("drawable fixture allocation"));
        let target = frame.lease().context_frame(0);
        lease.set_frame(target.clone());
        ContextLease::retain(&renderer, id)
            .fill_rectangle(Color::rgb(9, 8, 7), Rect::new(0, 0, 2, 2));
        assert_eq!(target.pixel(Point::new(1, 1)), Color::rgb(9, 8, 7));
        drop(lease);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ContextLease::retain(
                &renderer, id
            )))
            .is_err()
        );
    }

    /// Each context draws with its own colour, mode and frame, whatever
    /// another context did in between.
    #[test]
    fn interleaved_contexts_draw_with_their_own_state() {
        let renderer = Renderer::new();
        let owners = [
            LoadedContext::create(&renderer, c"first"),
            LoadedContext::create(&renderer, c"second"),
        ];
        let frames = [
            LoadedDrawable::create(&renderer, 0, 2, 1, 1).unwrap_or_else(|| panic!("first frame")),
            LoadedDrawable::create(&renderer, 0, 2, 1, 1).unwrap_or_else(|| panic!("second frame")),
        ];
        let [first, second] = owners.each_ref().map(LoadedContext::lease);
        first.set_frame(frames[0].lease().context_frame(0));
        second.set_frame(frames[1].lease().context_frame(0));
        first.set_foreground(Color::rgb(1, 2, 3));
        second.set_foreground(Color::rgb(4, 5, 6));
        first.draw_point(first.foreground(), Point::new(0, 0));
        second.draw_point(second.foreground(), Point::new(1, 0));
        first.draw_point(first.foreground(), Point::new(1, 0));
        let pixels = |frame: &LoadedDrawable| {
            let frame = frame.lease().context_frame(0);
            [frame.pixel(Point::new(0, 0)), frame.pixel(Point::new(1, 0))]
        };
        assert_eq!(pixels(&frames[0])[0], Color::rgb(1, 2, 3));
        assert_eq!(pixels(&frames[0])[1], Color::rgb(1, 2, 3));
        assert_eq!(pixels(&frames[1])[1], Color::rgb(4, 5, 6));
        assert_eq!(second.foreground(), Color::rgb(4, 5, 6));
    }

    #[test]
    fn a_clip_equal_to_the_whole_frame_is_no_clip() {
        let renderer = Renderer::new();
        let owner = LoadedContext::create(&renderer, c"clip");
        let context = owner.lease();
        let frame = LoadedDrawable::create(&renderer, 0, 8, 6, 1).unwrap();
        context.set_frame(frame.lease().context_frame(0));
        context.set_clip(Rect::new(0, 0, 8, 6));
        assert_eq!(context.clip_snapshot(), (Rect::new(0, 0, 8, 6), false));
        context.with_clip(Rect::new(1, 1, 2, 2), || {
            assert_eq!(context.clip_snapshot(), (Rect::new(1, 1, 2, 2), true));
        });
        assert_eq!(context.clip_snapshot(), (Rect::new(0, 0, 8, 6), false));
    }

    use super::super::drawable::LoadedDrawable;
}
