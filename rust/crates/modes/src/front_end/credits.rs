//! Bidirectional credits scrolling and communication outtakes, ported from uqm/credits.c.

mod control;
mod render;
use control::{CreditsControl, CreditsKeys};
use uqm_engine::time::counter_abi::ONE_SECOND;

pub(crate) mod runtime {
    use super::{
        render::{Resources, Session},
        *,
    };
    use crate::comm::dispatch::{present_outtake, Conversation};
    use crate::comm::locdata::{CPoint, CRect};
    use uqm_engine::battle::Cx;
    use uqm_engine::configuration::Configuration;
    use uqm_engine::graphics::{context::ContextLease, geometry::Point};
    use uqm_engine::observe::CheckpointView;
    use uqm_engine::observe::Io;
    use uqm_engine::sound::music;
    use uqm_engine::sound::music::MusicRequest;
    use uqm_engine::sound::resource_types::LoadedMusic;
    use uqm_engine::world::activity::activity_flags::CHECK_ABORT;

    struct Subtitles {
        configuration: Configuration,
        previous: u32,
    }

    impl Subtitles {
        fn enable(configuration: Configuration) -> Self {
            let previous = configuration.preferences().subtitles;
            configuration.update_preferences(|options| options.subtitles = 1);
            Self {
                configuration,
                previous,
            }
        }
    }

    impl Drop for Subtitles {
        fn drop(&mut self) {
            self.configuration
                .update_preferences(|options| options.subtitles = self.previous);
        }
    }

    fn outtakes(cx: &mut Cx<'_>, io: &mut Io<'_>, session: &mut Session<'_>, window: CRect) {
        const CONVERSATIONS: [Conversation; 15] = [
            Conversation::Zoqfotpik,
            Conversation::TalkingPet,
            Conversation::Orz,
            Conversation::Utwig,
            Conversation::Thradd,
            Conversation::Supox,
            Conversation::Syreen,
            Conversation::Shofixti,
            Conversation::Pkunk,
            Conversation::Yehat,
            Conversation::Druuge,
            Conversation::Urquan,
            Conversation::Vux,
            Conversation::Blackurq,
            Conversation::Arilou,
        ];
        let _subtitles = Subtitles::enable(cx.kernel.configuration.clone());
        let mut background = |window, now, io: &mut Io<'_>| {
            session.process_frame(now, Some(window), &mut |view| io.observer.checkpoint(&view));
        };
        for conversation in CONVERSATIONS {
            if cx.world.activity() & CHECK_ABORT != 0 {
                break;
            }
            present_outtake(cx, io, conversation, window, &mut background);
        }
    }

    pub fn credits(cx: &mut Cx<'_>, io: &mut Io<'_>, with_outtakes: bool) {
        let runtime = cx.kernel.input_runtime();
        let input = runtime.input();
        let music = LoadedMusic::load(&cx.kernel.content(), c"music.credits").ok();
        let context = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
        context.clear_clip();
        let screen = context.clip_rect();
        context.set_background(super::super::intro::BLACK_COLOR);
        context.clear();
        let Some(resources) = Resources::load(&cx.kernel.renderer, &cx.kernel.content()) else {
            return;
        };
        context.draw_stamp(&resources.background_frame(), Point { x: 0, y: 0 });
        context.fade_screen(253, (ONE_SECOND / 2) as i16);
        if with_outtakes {
            io.observer.checkpoint(&CheckpointView::CreditsStarted);
        }
        let width = screen.extent.width - 14;
        let window = CRect {
            corner: CPoint {
                x: (screen.extent.width - width) / 2,
                y: 5,
            },
            width,
            height: 0,
        };
        let mut session = Session::new(&context, &resources, with_outtakes);
        let suspended = input.scoped_callback(None);
        if with_outtakes {
            outtakes(cx, io, &mut session, window);
        }
        if cx.world.activity() & CHECK_ABORT == 0 {
            if with_outtakes {
                io.observer.checkpoint(&CheckpointView::CreditsReady);
            }
            if let Some(music) = &music {
                music::remember_music(
                    MusicRequest::Track(music.playback()),
                    true,
                    1,
                    cx.world.data.game.glob_flags & 8 == 0,
                );
            }
            input.set_menu_sounds(0, 0);
            cx.run_input(io, true, |cx, io| {
                let now = runtime.now();
                session.process_frame(now, None, &mut |view| io.observer.checkpoint(&view));
                let keep = session.controls.input(
                    CreditsKeys::read(input),
                    cx.world.activity() & CHECK_ABORT != 0,
                    now,
                );
                if keep {
                    runtime.sleep(cx, ONE_SECOND / CREDITS_FRAME_RATE as u32);
                }
                keep
            });
        }
        drop(suspended);
        uqm_engine::sound::heart_ffi::fade_music(&cx.kernel.renderer, 0, (ONE_SECOND / 2) as i16);
        drop(session);
        runtime.sleep_until(cx, context.fade_screen(252, (ONE_SECOND / 2) as i16));
        context.finish_color_transforms();
        if music.is_some() {
            music::stop_requested_music();
            drop(music);
        }
        uqm_engine::sound::heart_ffi::fade_music(&cx.kernel.renderer, 160, 0);
        drop(resources);
    }
}

pub use runtime::credits;
#[cfg(test)]
mod owned_tests;

const CREDITS_MAX_RATE: i32 = 130;
const CREDITS_FRAME_RATE: i32 = 36;
const MAX_CREDIT_FRAMES: usize = 32;

fn frame_index(index: i32) -> usize {
    ((index + MAX_CREDIT_FRAMES as i32) % MAX_CREDIT_FRAMES as i32) as usize
}

fn scroll_step(rate: i32) -> (i32, i32, u32) {
    let speed = rate.abs();
    if speed != 0 {
        let direction = rate / speed;
        let step = (speed + CREDITS_FRAME_RATE - 1) / CREDITS_FRAME_RATE;
        let delay = ONE_SECOND as i32 * step / speed;
        (direction, step * direction, delay as u32)
    } else {
        (0, 0, ONE_SECOND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_indices_wrap_in_both_directions() {
        assert_eq!(frame_index(-1), 31);
        assert_eq!(frame_index(0), 0);
        assert_eq!(frame_index(31), 31);
        assert_eq!(frame_index(32), 0);
        for index in 0..32 {
            assert_eq!(
                frame_index(frame_index(index + 1) as i32 - 1),
                index as usize
            );
        }
    }

    #[test]
    fn scrolling_uses_integer_frame_delay_and_directional_steps() {
        assert_eq!(scroll_step(0), (0, 0, 840));
        assert_eq!(scroll_step(9), (1, 1, 93));
        assert_eq!(scroll_step(-9), (-1, -1, 93));
        assert_eq!(scroll_step(36), (1, 1, 23));
        assert_eq!(scroll_step(37), (1, 2, 45));
        assert_eq!(scroll_step(130), (1, 4, 25));
        assert_eq!(scroll_step(-130), (-1, -4, 25));
        for rate in 1..=CREDITS_MAX_RATE {
            let (direction, step, delay) = scroll_step(rate);
            assert_eq!(direction, 1);
            assert_eq!(step, (rate + 35) / 36);
            assert_eq!(delay, (840 * step / rate) as u32);
            assert_eq!(scroll_step(-rate), (-1, -step, delay));
        }
    }
}
