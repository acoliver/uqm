//! Native input repeat, nested loops and battle controls.

use uqm_engine::threading::pacing::yield_input_loop;

#[cfg(feature = "debug-process")]
use crate::front_end::uqmdebug::debug_key_pressed_synchronous;
#[cfg(feature = "debug-process")]
use uqm_engine::battle::statistics::{delta_crew, delta_energy};
#[cfg(feature = "debug-process")]
use uqm_engine::input_port::frames::KEY_DEBUG;
use uqm_engine::input_port::frames::{
    KEY_EXIT, KEY_MENU_BACKSPACE, KEY_MENU_CANCEL, KEY_MENU_DELETE, KEY_MENU_DOWN, KEY_MENU_LEFT,
    KEY_MENU_PAGE_DOWN, KEY_MENU_PAGE_UP, KEY_MENU_RIGHT, KEY_MENU_SELECT, KEY_MENU_SPECIAL,
    KEY_MENU_UP, KEY_PAUSE,
};
use uqm_engine::{
    battle::Cx,
    input::{InputControls, InputSession},
};

pub(crate) mod live {
    use super::*;

    pub fn reset_key_repeat(input: &InputControls) {
        input.reset_repeat(uqm_engine::host::now_ticks());
    }

    pub fn update_input_state(cx: &mut Cx<'_>, input: &InputSession) {
        if !cx.kernel.renderer.game_active() {
            crate::ui::util::sleep_game(cx);
        }
        if input.paused() {
            crate::ui::util::pause_game(cx, input);
        }
        if input.exit_requested() {
            confirm_exit(cx, input);
        }
        let before_frame = input.immediate();
        input.begin_input_frame();
        let after_frame = input.immediate();
        let now = uqm_engine::host::now_ticks();
        input.advance(before_frame, after_frame, now);
        let current = input.current();
        if current.menu[KEY_PAUSE as usize] != 0 {
            input.set_paused(true);
        }
        if current.menu[KEY_EXIT as usize] != 0 {
            input.set_exit_requested(true);
        }
        #[cfg(feature = "debug-process")]
        if input.pulsed().menu[KEY_DEBUG as usize] != 0 {
            debug_key_pressed_synchronous(cx, delta_crew, delta_energy);
        }
    }

    pub fn set_menu_repeat_delay(
        input: &InputControls,
        min: u32,
        max: u32,
        step: u32,
        gestalt: u32,
    ) {
        input.configure_repeat(min, max, step, gestalt != 0, uqm_engine::host::now_ticks());
    }

    pub fn flush_input(input: &InputSession) {
        input.reset_controls();
        input.clear_menu_state();
    }

    pub(super) fn menu_sound_flags(state: &uqm_engine::input::frames::InputState) -> u16 {
        [
            KEY_MENU_UP,
            KEY_MENU_DOWN,
            KEY_MENU_LEFT,
            KEY_MENU_RIGHT,
            KEY_MENU_SELECT,
            KEY_MENU_CANCEL,
            KEY_MENU_SPECIAL,
            KEY_MENU_PAGE_UP,
            KEY_MENU_PAGE_DOWN,
            KEY_MENU_DELETE,
        ]
        .into_iter()
        .enumerate()
        .fold(0, |flags, (bit, key)| {
            flags | (u16::from(state.menu[key as usize] != 0) << bit)
        }) | (u16::from(state.menu[KEY_MENU_BACKSPACE as usize] != 0) << 9)
    }

    pub fn any_button_press(cx: &mut Cx<'_>, input: &InputSession, _special: u32) -> u32 {
        update_input_state(cx, input);
        u32::from(input.current().any_button_pressed())
    }

    pub fn confirm_exit(cx: &mut Cx<'_>, input: &InputSession) -> bool {
        let old = input.repeat_config();
        input.set_default_menu_repeat(uqm_engine::host::now_ticks());
        let result = crate::ui::confirm::do_confirm_exit(cx, input);
        set_menu_repeat_delay(input, old.0, old.1, old.2, u32::from(old.3));
        result
    }
}
mod driver;
pub mod frame;
pub use driver::{InputObserver, NativeInputRuntime};
pub use live::*;

/// Install the native input owner and the mode services it dispatches.
pub fn install(
    kernel: &mut uqm_engine::Kernel,
    controls: InputControls,
    observer: Option<std::sync::Arc<dyn InputObserver>>,
) {
    let runtime = NativeInputRuntime::new(observer, controls, kernel.configuration.clone());
    crate::battle::services::install(kernel);
    kernel.install_options_menu(|cx, io| {
        crate::front_end::gameopt::game_options(cx, io, None).resumes()
    });
    kernel.install_input_runtime(std::rc::Rc::new(runtime));
}

#[cfg(test)]
mod tests;
