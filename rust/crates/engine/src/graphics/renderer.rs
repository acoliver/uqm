//! The renderer: one owner of the graphics state of the thread that draws.
//!
//! A [`Renderer`] is a handle to its state; clones share it and the handle
//! is not `Send`. Leases, owners and queued commands keep the handle of the
//! renderer that issued them. The state is reached through
//! [`Renderer::with`], which must not be re-entered: every operation takes
//! the state for one step and releases it before calling out (callbacks,
//! event pumping, presentation observers). Screen commands a step queues are
//! pushed after it releases the state, because a full queue is flushed
//! first.
use super::canvas::{Canvas, PixelFormat};
use super::colormap::ColorMapTable;
use super::dcq::{DrawCommand, Queue, Screen};
use super::present::Presentation;
use super::state::{
    Graphics, VideoMode, GFXFLAGS_SHOWFPS, GSCALE_IDENTITY, SCREEN_HEIGHT, SCREEN_WIDTH,
};
use std::cell::RefCell;
use std::rc::Rc;

/// A handle to one renderer's graphics state.
#[derive(Clone)]
pub struct Renderer(Rc<RefCell<Graphics>>);

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renderer")
    }
}

/// Handles are equal when they name the same renderer.
impl PartialEq for Renderer {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Renderer {}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

fn now() -> u32 {
    crate::time::counter_abi::get_time_counter()
}

impl Renderer {
    /// A renderer with no screens and no display.
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(Graphics::new())))
    }

    /// Run `step` on the graphics state, then push the screen commands it
    /// queued.
    pub(crate) fn with<R>(&self, step: impl FnOnce(&mut Graphics) -> R) -> R {
        let (result, pending) = {
            let mut graphics = self
                .0
                .try_borrow_mut()
                .unwrap_or_else(|_| panic!("graphics state re-entered"));
            let result = step(&mut graphics);
            (result, graphics.take_pending())
        };
        for command in pending {
            self.push(command);
        }
        result
    }

    /// C: `TFB_DrawCommandQueue_Push`, flushing first when the queue is full.
    fn push(&self, command: DrawCommand) {
        while self.with(|g| g.queue.full()) {
            self.reset_batch();
            self.flush_ex(true);
        }
        self.with(|g| g.queue.push(command));
    }

    // ----- lifecycle -------------------------------------------------------

    /// Create the screens, queue and bounding box for `mode` and show them
    /// on `display` (C: `TFB_InitGraphics` after the window exists).
    pub(crate) fn init(&self, mode: VideoMode, display: Option<Presentation>) {
        self.with(|g| {
            assert!(g.screens.is_empty(), "graphics already initialized");
            g.video = mode;
            g.screens = Screen::ALL
                .iter()
                .map(|_| Canvas::new(PixelFormat::Rgbx, SCREEN_WIDTH, SCREEN_HEIGHT))
                .collect();
            g.queue = Queue::new();
            g.bbox = super::bbox::BoundingBox::new();
            g.bbox.init(SCREEN_WIDTH, SCREEN_HEIGHT);
            g.display = display;
        });
    }

    /// Release the screens and the display (C: `TFB_UninitGraphics`).
    pub(crate) fn uninit(&self) -> Option<Presentation> {
        self.purge();
        self.with(|g| {
            g.screens.clear();
            g.display.take()
        })
    }

    /// Lend the observing run's sink to this renderer.
    pub fn install_trace(&self, trace: crate::collections::observation::Sink) {
        self.with(|g| g.trace = trace);
    }

    /// Screens without a display, for headless replay and tests. Panics
    /// when graphics are already initialized.
    pub fn init_headless(&self, mode: VideoMode) {
        self.init(mode, None);
    }

    /// Release headless screens.
    pub fn uninit_headless(&self) {
        assert!(self.uninit().is_none(), "headless graphics had a display");
    }

    pub fn initialized(&self) -> bool {
        self.with(|g| !g.screens.is_empty())
    }

    /// Fail fast when `what` runs before the screens exist.
    pub fn require_initialized(&self, what: &str) {
        assert!(self.initialized(), "{what} requires initialized graphics");
    }

    pub fn video_mode(&self) -> VideoMode {
        self.with(|g| g.video)
    }

    pub fn quit_posted(&self) -> bool {
        self.with(|g| g.quit_posted)
    }

    pub fn game_active(&self) -> bool {
        self.with(|g| g.game_active)
    }

    /// C: `TFB_DrawScreen_ReinitVideo`: queue a mode switch.
    pub fn reinit_video(&self, mode: VideoMode) {
        self.with(|g| g.enqueue(DrawCommand::ReinitVideo(mode)));
    }

    /// Draw directly onto a screen canvas, outside the queue (movie frames).
    pub fn draw_on_screen<R>(&self, screen: Screen, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        self.with(|g| draw(g.screen(screen)))
    }

    // ----- scale -----------------------------------------------------------

    /// C: `SetGraphicScale`; zero means identity. Returns the previous scale.
    pub fn set_graphic_scale(&self, scale: i32) -> i32 {
        self.with(|g| {
            std::mem::replace(
                &mut g.scale,
                if scale == 0 { GSCALE_IDENTITY } else { scale },
            )
        })
    }

    pub fn graphic_scale(&self) -> i32 {
        self.with(|g| g.scale)
    }

    /// C: `SetGraphicScaleMode`. Returns the previous mode.
    pub fn set_graphic_scale_mode(&self, mode: i32) -> i32 {
        assert!((1..=3).contains(&mode), "graphic scale mode {mode}");
        self.with(|g| std::mem::replace(&mut g.scale_mode, mode))
    }

    pub fn graphic_scale_mode(&self) -> i32 {
        self.with(|g| g.scale_mode)
    }

    // ----- colour maps -----------------------------------------------------

    /// C: `InitColorMaps`.
    pub fn init_color_maps(&self) {
        self.with(|g| g.colormaps.init());
    }

    /// C: `UninitColorMaps`.
    pub fn uninit_color_maps(&self) {
        self.with(|g| g.colormaps.uninit());
    }

    /// C: `SetColorMap`. A malformed table (game content) is reported and
    /// leaves every map unchanged.
    pub fn set_color_map(&self, bytes: &[u8]) {
        match ColorMapTable::parse(bytes) {
            Ok(table) => self.with(|g| g.colormaps.set(table)),
            Err(error) => log::error!("SetColorMap: {error}"),
        }
    }

    /// C: `GetFadeAmount`.
    pub fn fade_amount(&self) -> i32 {
        let now = now();
        self.with(|g| g.colormaps.fade_amount(now))
    }

    /// C: `FadeScreen`: start a fade; returns the tick it ends.
    pub fn fade_screen(&self, kind: u32, interval: i16) -> u32 {
        let now = now();
        self.with(|g| {
            let quit = g.quit_posted;
            g.colormaps.fade_screen(kind, interval, now, quit)
        })
    }

    /// C: `XFormColorMap`: returns the tick the transform ends; a malformed
    /// table is reported and starts nothing.
    pub fn xform_color_map(&self, bytes: &[u8], interval: i16) -> u32 {
        let table = match ColorMapTable::parse(bytes) {
            Ok(table) => table,
            Err(error) => {
                log::error!("XFormColorMap: {error}");
                return 0;
            }
        };
        let now = now();
        self.with(|g| {
            let quit = g.quit_posted;
            g.colormaps.xform(table, interval, now, quit)
        })
    }

    /// C: `XFormColorMap_step`.
    pub fn step_color_map_xforms(&self) -> bool {
        let now = now();
        self.with(|g| g.colormaps.step(now))
    }

    /// C: `FlushColorXForms`.
    pub fn flush_color_xforms(&self) {
        self.with(|g| g.colormaps.flush_xforms());
    }

    // ----- the draw command queue ------------------------------------------

    /// C: `TFB_BatchGraphics`.
    pub fn batch(&self) {
        self.with(|g| g.queue.batch());
    }

    /// C: `TFB_UnbatchGraphics`.
    pub fn unbatch(&self) {
        self.with(|g| g.queue.unbatch());
    }

    /// C: `TFB_GetBatchDepth`.
    pub fn batch_depth(&self) -> i32 {
        self.with(|g| g.queue.batch_depth())
    }

    /// Apply exactly `levels` batch corrections: positive ends batches,
    /// negative begins them.
    pub fn correct_batch_by(&self, levels: i32) {
        for _ in 0..levels.max(0) {
            self.unbatch();
        }
        for _ in 0..(-levels).max(0) {
            self.batch();
        }
    }

    /// C: `TFB_DrawScreen_Callback`: run `callback` when the queue reaches
    /// it.
    pub fn callback(&self, callback: impl FnOnce() + 'static) {
        self.with(|g| g.enqueue(DrawCommand::Callback(Box::new(callback))));
    }

    /// C: `TFB_BatchReset`.
    pub fn reset_batch(&self) {
        self.with(|g| g.queue.reset_batch());
    }

    /// C: `TFB_FlushGraphics`: replay the queue and present.
    pub fn flush(&self) {
        self.flush_ex(false);
    }

    /// C: `FlushGraphics` / `TFB_DrawScreen_WaitForSignal`: replay the
    /// queue, presenting unless batching is active.
    pub fn wait_for_signal(&self) {
        if self.batch_depth() > 0 {
            self.unbatch();
            self.flush_ex(true);
            self.batch();
        } else {
            self.flush();
        }
    }

    /// C: `TFB_FlushGraphicsEx`.
    pub fn flush_ex(&self, skip_swap: bool) {
        if self.with(|g| g.queue.visible() == 0) {
            let fade = self.fade_amount();
            let (swap, transition) = self.with(|g| {
                let transition = g.transition_amount;
                let last = &g.flush;
                let swap = !skip_swap
                    && ((fade != 255 && fade != last.last_fade)
                        || (transition != 255 && transition != last.last_transition)
                        || (fade == 255 && last.last_fade != 255)
                        || (transition == 255 && last.last_transition != 255));
                (swap, transition)
            });
            if swap {
                self.swap_buffers(super::present::Redraw::Fading);
            } else {
                crate::threading::task_switch();
            }
            self.with(|g| {
                g.flush.last_fade = fade;
                g.flush.last_transition = transition;
            });
            return;
        }
        if self.with(|g| g.video.flags & GFXFLAGS_SHOWFPS != 0) {
            self.compute_fps();
        }
        self.with(|g| g.bbox.reset());
        while let Some(command) = self.with(|g| g.queue.pop()) {
            self.execute(command);
        }
        if !skip_swap {
            self.swap_buffers(super::present::Redraw::No);
        }
        self.with(|g| g.flush.rendered_frames += 1);
    }

    /// Execute the committed draws without publishing a frame.
    pub fn drain(&self) {
        self.flush_ex(true);
    }

    /// Drain the committed draws, then publish the frame they composed.
    pub fn commit(&self) {
        self.drain();
        self.swap_buffers(super::present::Redraw::No);
    }

    fn compute_fps(&self) {
        let now = now();
        self.with(|g| {
            let f = &mut g.flush;
            let delta = now.wrapping_sub(f.last_time);
            f.last_time = now;
            f.fps_counter = f.fps_counter.wrapping_add(delta);
            if f.fps_counter > 840 / 100 {
                log::info!(
                    "fps {:.2}, effective {:.2}",
                    840.0f32 / delta as f32,
                    840.0f32 * f.rendered_frames as f32 / f.fps_counter as f32
                );
                f.fps_counter = 0;
                f.rendered_frames = 0;
            }
        });
    }

    fn execute(&self, command: DrawCommand) {
        match command {
            DrawCommand::Callback(callback) => callback(),
            DrawCommand::ReinitVideo(mode) => self.apply_video_mode(mode),
            command => self.with(|g| super::state::execute_drawing(g, command)),
        }
    }

    /// Discard visible and hidden work. Command-owned storage is released
    /// outside the state borrow because callbacks may hold contexts or
    /// drawable owners.
    pub fn purge(&self) {
        loop {
            let commands: Vec<_> = self.with(|g| g.queue.drain().collect());
            if commands.is_empty() {
                break;
            }
            drop(commands);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_renderers_keep_separate_queues_and_screens() {
        let first = Renderer::new();
        let second = Renderer::new();
        assert_ne!(first, second);
        assert_eq!(first, first.clone());
        first.init_headless(VideoMode::default());
        assert!(!second.initialized());
        second.init_headless(VideoMode::default());
        first.batch();
        first.draw_on_screen(Screen::Main, |canvas| canvas.set_pixel(1, 1, 0x0102_0300));
        assert_eq!((first.batch_depth(), second.batch_depth()), (1, 0));
        assert_eq!(
            second.draw_on_screen(Screen::Main, |canvas| canvas.pixel(1, 1)),
            0
        );
        first.reset_batch();
        first.uninit_headless();
        assert!(second.initialized());
        second.uninit_headless();
    }

    /// Owners keep the renderer that made them: equal names in two
    /// renderers stay apart, and a release waits in its own renderer's
    /// queue only.
    #[test]
    fn owners_release_into_the_renderer_that_created_them() {
        use super::super::drawable::LoadedDrawable;

        let first = Renderer::new();
        let second = Renderer::new();
        let a =
            LoadedDrawable::create(&first, 0, 2, 2, 1).unwrap_or_else(|| panic!("first drawable"));
        let b = LoadedDrawable::create(&second, 0, 3, 1, 1)
            .unwrap_or_else(|| panic!("second drawable"));
        assert_eq!(a.drawable(), b.drawable());
        assert_eq!((a.renderer(), b.renderer()), (&first, &second));
        assert_eq!(a.lease().frame_rect(0).extent.width, 2);
        assert_eq!(b.lease().frame_rect(0).extent.width, 3);
        let images = |renderer: &Renderer| renderer.with(|g| (g.images.len(), g.queue.visible()));
        drop(a);
        assert_eq!((images(&first), images(&second)), ((1, 1), (1, 0)));
        first.flush_ex(true);
        assert_eq!((images(&first), images(&second)), ((0, 0), (1, 0)));
        assert_eq!(b.lease().frame_count(), 1);
    }

    #[test]
    fn scale_and_batch_corrections_restore_their_previous_values() {
        let renderer = Renderer::new();
        assert_eq!(renderer.set_graphic_scale(0), GSCALE_IDENTITY);
        assert_eq!(renderer.set_graphic_scale(512), GSCALE_IDENTITY);
        assert_eq!(renderer.graphic_scale(), 512);
        assert_eq!(renderer.set_graphic_scale_mode(2), 1);
        assert_eq!(renderer.graphic_scale_mode(), 2);
        renderer.correct_batch_by(-2);
        assert_eq!(renderer.batch_depth(), 2);
        renderer.correct_batch_by(2);
        assert_eq!(renderer.batch_depth(), 0);
    }
}
