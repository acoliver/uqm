//! Conversation intro publication through the retained session.
use super::*;
/// The `CIM_CROSSFADE_SPACE` clip: the whole SIS space window
/// (`SIS_ORG_X`, `SIS_ORG_Y`, `SIS_SCREEN_WIDTH`, `SIS_SCREEN_HEIGHT`).
pub(super) fn sis_space_rect() -> uqm_engine::graphics::geometry::Rect {
    use crate::starbase::ids::{RadarLayout, SIS_ORG_X, SIS_ORG_Y};
    use uqm_engine::graphics::state::{SCREEN_HEIGHT, SCREEN_WIDTH};
    let layout = RadarLayout::for_screen(SCREEN_WIDTH, SCREEN_HEIGHT);
    uqm_engine::graphics::geometry::Rect::new(
        SIS_ORG_X,
        SIS_ORG_Y as i16,
        layout.sis_screen_width as i16,
        layout.sis_screen_height as i16,
    )
}

pub(super) fn comm_intro_transition(_comm: &mut Comm, _input: &InputSession) {
    #[cfg(not(test))]
    {
        use std::ffi::c_uint;
        const FADE_ALL_TO_COLOR: u32 = 253;

        // Ported from c_CommIntroTransition in rust_comm.c
        let mode = _comm.intro_mode() as u32;
        let fade_time = _comm.fade_time();

        // CIM_DEFAULT from comm.h
        const CIM_DEFAULT: c_uint = 0;

        let context = _comm.animation_context();
        let intro_batch = _comm
            .display
            .assets
            .as_mut()
            .unwrap_or_else(|| panic!("conversation assets not loaded"))
            .intro_batch
            .take()
            .unwrap_or_else(|| panic!("conversation intro batch not started"));
        match intro_transition(mode, fade_time) {
            IntroTransition::CrossfadeScreen => {
                context.transition(_input, None);
                drop(intro_batch);
            }
            IntroTransition::CrossfadeSpace => {
                context.transition(_input, Some(sis_space_rect()));
                drop(intro_batch);
            }
            IntroTransition::CrossfadeWindow => {
                let window = _comm.display.window;
                context.transition(
                    _input,
                    Some(uqm_engine::graphics::geometry::Rect {
                        corner: window.corner,
                        extent: uqm_engine::graphics::geometry::Extent {
                            width: window.width,
                            height: window.height,
                        },
                    }),
                );
                drop(intro_batch);
            }
            IntroTransition::FadeInScreen { fade_time } => {
                drop(intro_batch);
                context.fade_screen(FADE_ALL_TO_COLOR, fade_time);
            }
        }

        _comm.set_intro_mode(crate::comm::CommIntroMode::from(CIM_DEFAULT));
    }
}
