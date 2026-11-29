//! Presenting the screens on the display, ported from sdl_common.c and
//! sdl2_common.c (GPL-2.0-or-later).
use super::committed_frame::CommittedFrame;
use super::dcq::DrawCommand;
use super::geometry::Rect;
use super::presentation_diagnostics::PresentationSample;
use super::presented_frame::PresentedFrame;
use super::renderer::Renderer;
use super::state::{self, VideoMode, GFXFLAGS_FULLSCREEN};
use crate::host::Display;
#[cfg(test)]
#[path = "present_tests.rs"]
mod callback_tests;

/// Watches the frames the display shows (automation and replay capture).
pub trait PresentObserver {
    /// Whether to skip presenting (an observer that has finished).
    fn suppress_present(&mut self) -> bool;
    /// At the presentation boundary: the presentation count and the samples
    /// since the last one; a returned generation reads the frame back.
    fn capture(&mut self, count: u64, samples: &[PresentationSample]) -> Option<u64>;
    /// After the frame is shown, with its readback if one was captured.
    fn presented(&mut self, frame: Option<PresentedFrame>);
}

/// The display and the observer of what it shows.
pub(crate) struct Presentation {
    pub display: Box<dyn Display>,
    pub observer: Option<Box<dyn PresentObserver>>,
}

/// C: the `TFB_REDRAW_*` values passed to `TFB_SwapBuffers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redraw {
    No = 0,
    Fading = 1,
    Expose = 2,
    Yes = 3,
}

impl Renderer {
    /// C: `TFB_SwapBuffers`: compose the main screen, a running transition,
    /// the fade and the system box, and show them when anything changed.
    pub fn swap_buffers(&self, redraw: Redraw) {
        let mut observer = self.with(|g| {
            g.display
                .as_mut()
                .and_then(|presentation| presentation.observer.take())
        });
        if observer
            .as_mut()
            .is_some_and(|observer| observer.suppress_present())
        {
            self.restore_observer(observer);
            return;
        }
        let fade = self.fade_amount();
        if let Some((mut presentation, committed)) = self.prepare_frame(redraw, fade) {
            let frame = presentation
                .display
                .present(&committed.view(), &mut |count, samples| {
                    observer
                        .as_mut()
                        .and_then(|observer| observer.capture(count, samples))
                });
            self.with(|g| {
                assert!(g.display.is_none(), "display replaced during presentation");
                g.display = Some(presentation);
            });
            if let Some(observer) = observer.as_mut() {
                observer.presented(frame);
            }
        }
        self.restore_observer(observer);
    }

    fn prepare_frame(&self, redraw: Redraw, fade: i32) -> Option<(Presentation, CommittedFrame)> {
        self.with(|g| {
            let transition = g.transition_amount;
            let swap = &mut g.swap;
            let mut force = redraw as i32;
            if redraw == Redraw::No
                && !g.bbox.valid
                && fade == 255
                && transition == 255
                && swap.last_fade == 255
                && swap.last_transition == 255
            {
                return None;
            }
            if redraw == Redraw::No
                && (fade != 255
                    || transition != 255
                    || swap.last_fade != 255
                    || swap.last_transition != 255)
            {
                force = Redraw::Fading as i32;
            }
            swap.last_fade = fade;
            swap.last_transition = transition;
            let system_box = swap.system_box;
            let presentation = g.display.take()?;
            let frame = CommittedFrame::new(
                &g.screens,
                force,
                transition,
                g.transition_clip,
                fade,
                system_box,
            );
            Some((presentation, frame))
        })
    }

    fn restore_observer(&self, observer: Option<Box<dyn PresentObserver>>) {
        if observer.is_some() {
            self.with(|g| {
                if let Some(presentation) = g.display.as_mut() {
                    presentation.observer = observer;
                }
            });
        }
    }

    /// Record a diagnostic sample with the display, if there is one.
    pub(crate) fn record(&self, sample: PresentationSample) {
        self.with(|g| {
            if let Some(presentation) = g.display.as_mut() {
                presentation.display.record(sample);
            }
        });
    }

    /// Whether a display is open.
    pub fn has_display(&self) -> bool {
        self.with(|g| g.display.is_some())
    }

    /// The display window's SDL id and client bounds; `None` without a
    /// display.
    #[cfg(feature = "debug-process")]
    pub fn native_window(&self, show: bool) -> Option<(u32, (i32, i32, u32, u32))> {
        self.with(|g| {
            g.display
                .as_mut()
                .map(|presentation| presentation.display.native_window(show))
        })
    }

    /// C: `SetSystemRect` / `ClearSystemRect`: an area of the main screen
    /// drawn over the fade.
    pub fn set_system_rect(&self, rect: Option<Rect>) {
        self.with(|g| g.swap.system_box = rect);
    }

    /// Open the window and create the screens, leaving no display on
    /// failure.
    pub fn init_graphics(
        &self,
        platform: &dyn crate::host::Platform,
        driver: i32,
        flags: i32,
        options: GraphicsOptions,
        width: i32,
        height: i32,
    ) -> Result<(), String> {
        let display = platform.open_display(flags, options.native_position, width, height)?;
        self.init(
            VideoMode {
                driver,
                flags,
                width,
                height,
            },
            Some(Presentation {
                display,
                observer: options.observer,
            }),
        );
        Ok(())
    }

    /// C: `TFB_UninitGraphics`.
    pub fn uninit_graphics(&self) {
        drop(self.uninit());
    }

    /// C: `TFB_ReInitGraphics`: apply a new mode to the open display.
    fn reinit_graphics(&self, mode: VideoMode) -> Result<(), String> {
        self.with(|g| {
            g.video.flags = mode.flags;
            let presentation = g
                .display
                .as_mut()
                .unwrap_or_else(|| panic!("video reinitialized without a display"));
            presentation
                .display
                .reconfigure(mode.flags, mode.width, mode.height)?;
            g.video = VideoMode { driver: 1, ..mode };
            Ok(())
        })
    }

    /// The queued `REINITVIDEO` command: switch modes, falling back to the
    /// previous one, then redraw.
    pub(super) fn apply_video_mode(&self, mode: VideoMode) {
        let previous = self.video_mode();
        if self.reinit_graphics(mode).is_err() {
            log::error!("Could not provide requested mode: reverting to last known driver.");
            if self.reinit_graphics(previous).is_err() {
                panic!("Video reinitialization failed after restoring the previous mode");
            }
        }
        self.swap_buffers(Redraw::Yes);
    }

    /// Queue a switch between fullscreen and windowed.
    pub fn toggle_fullscreen(&self) {
        self.with(|g| {
            let mode = VideoMode {
                flags: g.video.flags ^ GFXFLAGS_FULLSCREEN,
                ..g.video
            };
            g.enqueue(DrawCommand::ReinitVideo(mode));
        });
    }
}

pub fn swap_buffers(redraw: Redraw) {
    state::thread_renderer().swap_buffers(redraw);
}

pub(crate) fn record(sample: PresentationSample) {
    state::thread_renderer().record(sample);
}

pub fn has_display() -> bool {
    state::thread_renderer().has_display()
}

#[cfg(feature = "debug-process")]
pub fn native_window(show: bool) -> Option<(u32, (i32, i32, u32, u32))> {
    state::thread_renderer().native_window(show)
}

pub fn set_system_rect(rect: Option<Rect>) {
    state::thread_renderer().set_system_rect(rect);
}

/// Options for opening the display.
#[derive(Default)]
pub struct GraphicsOptions {
    /// A borderless window at this desktop position (automation).
    pub native_position: Option<(i32, i32)>,
    pub observer: Option<Box<dyn PresentObserver>>,
}

pub fn init_graphics(
    platform: &dyn crate::host::Platform,
    driver: i32,
    flags: i32,
    options: GraphicsOptions,
    width: i32,
    height: i32,
) -> Result<(), String> {
    state::thread_renderer().init_graphics(platform, driver, flags, options, width, height)
}

pub fn uninit_graphics() {
    state::thread_renderer().uninit_graphics();
}

pub fn toggle_fullscreen() {
    state::thread_renderer().toggle_fullscreen();
}

/// C: `TFB_SetGamma`: the renderer has no gamma control.
pub fn set_gamma(_gamma: f32) -> bool {
    false
}

/// C: `TFB_SupportsHardwareScaling`.
pub fn supports_hardware_scaling() -> bool {
    true
}

/// A frame through the display, with what composition it carried; used by
/// tests of the swap rules.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::geometry::Color;
    use crate::host::{Layer, PresentFrame};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Shown {
        frames: Vec<(i32, i32, i32, usize)>,
        pixels: Vec<Color>,
        reconfigurations: Vec<(i32, i32, i32)>,
    }

    struct Recorder(Rc<RefCell<Shown>>);

    impl Display for Recorder {
        fn present(
            &mut self,
            frame: &PresentFrame<'_>,
            _: &mut dyn FnMut(u64, &[PresentationSample]) -> Option<u64>,
        ) -> Option<PresentedFrame> {
            self.0.borrow_mut().frames.push((
                frame.force_redraw,
                frame.transition,
                frame.fade,
                frame.layers.len(),
            ));
            let Layer::Screen { canvas, .. } = &frame.layers[0] else {
                panic!("first layer is the main screen");
            };
            self.0.borrow_mut().pixels.push(canvas.color_at(3, 4));
            None
        }

        fn record(&mut self, _: PresentationSample) {}

        #[cfg(feature = "debug-process")]
        fn native_window(&mut self, _: bool) -> (u32, (i32, i32, u32, u32)) {
            (0, (0, 0, 0, 0))
        }

        fn reconfigure(&mut self, flags: i32, width: i32, height: i32) -> Result<(), String> {
            self.0
                .borrow_mut()
                .reconfigurations
                .push((flags, width, height));
            if width == 800 {
                return Err("requested mode unavailable".into());
            }
            Ok(())
        }
    }

    #[test]
    fn swaps_skip_unchanged_frames_and_compose_the_system_box() {
        let shown = Rc::new(RefCell::new(Shown::default()));
        state::thread_renderer().init(
            VideoMode::default(),
            Some(Presentation {
                display: Box::new(Recorder(shown.clone())),
                observer: None,
            }),
        );
        swap_buffers(Redraw::No);
        assert!(shown.borrow().frames.is_empty());
        swap_buffers(Redraw::Expose);
        set_system_rect(Some(Rect::new(1, 2, 3, 4)));
        swap_buffers(Redraw::Yes);
        assert_eq!(shown.borrow().frames, [(2, 255, 255, 1), (3, 255, 255, 2)]);
        set_system_rect(None);
        drop(state::thread_renderer().uninit());
    }

    #[test]
    fn reconfigure_is_an_ordered_barrier_and_callback_appends_drain_without_a_final_swap() {
        use crate::graphics::{context::LoadedContext, drawable::LoadedDrawable, geometry::Point};

        let shown = Rc::new(RefCell::new(Shown::default()));
        let previous = VideoMode {
            driver: 1,
            flags: 0,
            width: 640,
            height: 480,
        };
        state::thread_renderer().init(
            previous,
            Some(Presentation {
                display: Box::new(Recorder(shown.clone())),
                observer: None,
            }),
        );
        let display = LoadedDrawable::display(0);
        let owner = LoadedContext::create(c"ordered reconfigure");
        let context = owner.lease();
        context.set_frame(display.lease().context_frame(0));
        let first = Color::rgb(31, 67, 99);
        let second = Color::rgb(113, 151, 193);
        let pending = context.batch();
        context.draw_point(first, Point::new(3, 4));
        state::reinit_video(VideoMode {
            width: 800,
            height: 600,
            flags: GFXFLAGS_FULLSCREEN,
            ..previous
        });
        let appended = context.clone();
        state::callback(move || appended.draw_point(second, Point::new(3, 4)));
        drop(pending);
        state::flush_ex(true);
        assert_eq!(state::video_mode(), previous);
        assert_eq!(
            shown.borrow().reconfigurations,
            [(GFXFLAGS_FULLSCREEN, 800, 600), (0, 640, 480)]
        );
        assert_eq!(shown.borrow().pixels, [first]);
        assert_eq!(context.batch_depth(), 0);
        swap_buffers(Redraw::No);
        assert_eq!(shown.borrow().pixels, [first, second]);
        drop(state::thread_renderer().uninit());
    }

    #[test]
    fn reconfiguration_keeps_the_screen_canvases_and_records_the_mode() {
        use super::super::dcq::Screen;
        init_graphics(
            crate::host::platform(),
            1,
            0,
            GraphicsOptions::default(),
            640,
            480,
        )
        .unwrap();
        state::draw_on_screen(Screen::Main, |canvas| canvas.set_pixel(3, 4, 0x1234_5600));
        state::reinit_video(VideoMode {
            driver: 1,
            flags: GFXFLAGS_FULLSCREEN,
            width: 640,
            height: 480,
        });
        state::reinit_video(VideoMode {
            driver: 1,
            flags: 0,
            width: 800,
            height: 600,
        });
        state::flush();
        let mode = state::video_mode();
        assert_eq!((mode.width, mode.height, mode.flags), (800, 600, 0));
        assert_eq!(
            state::draw_on_screen(Screen::Main, |canvas| canvas.pixel(3, 4)),
            0x1234_5600
        );
        uninit_graphics();
        assert!(!state::initialized());
    }
}
