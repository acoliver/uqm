//! Game options, naming, and save/load selection, ported from `uqm/gameopt.c`.

#[cfg(test)]
mod picker_tests;

mod layout;
mod naming;
mod preview;
mod render;
#[cfg(test)]
mod render_tests;

mod picker;
#[cfg(test)]
use picker::picker_slot;
use picker::SAVES_PER_PAGE;
pub use picker::{picker_action, PickerAction};
pub use runtime::game_options;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsOutcome {
    Resume,
    Leave,
}

impl OptionsOutcome {
    pub fn resumes(self) -> bool {
        self == Self::Resume
    }
}

pub(crate) mod runtime {
    use super::layout::{BLACK_COLOR, CAPTAIN_NAME_RECT, SHIP_NAME_RECT};
    use super::naming::{draw_name_string, draw_save_name_string};

    mod save_load;

    use super::{OptionsOutcome, PickerAction, SAVES_PER_PAGE};
    use crate::starbase::ids::{NAMING_STRING_BASE, OPTION_STRING_BASE, SAFE_X};
    use crate::ui::menu::choice::{self, CombatSpeed, Game, Settings};
    use crate::ui::settings::{play_menu_sound, OPT_PC};
    use crate::ui::sis::{draw_status_message, set_flash_rect, set_menu_flash};
    use save_load::pick_game;
    use uqm_engine::graphics::context::ContextLease;
    use uqm_engine::input_port::frames::*;
    use uqm_engine::time::counter_abi::ONE_SECOND;
    use uqm_engine::world::{
        activity::activity_flags::{CHECK_ABORT, CHECK_LOAD},
        SOUND_DISABLED,
    };
    use uqm_engine::world::{generation::SolarSnapshot, MUSIC_DISABLED};
    use uqm_engine::{battle::Cx, input::InputSession, observe::Io, Kernel};

    const SIS_NAME_SIZE: usize = 16;
    const SAVE_NAME_SIZE: usize = uqm_save::types::SAVE_NAME_SIZE;
    const CYBORG_ENABLED: u8 = 32;
    const COMBAT_SPEED_SHIFT: u32 = 6;
    const COMBAT_SPEED_MASK: u8 = 192;
    const NUM_COMBAT_SPEEDS: u8 = 4;
    const MENU_SUCCESS: u16 = 1;
    const MENU_FAILURE: u16 = 2;

    const DDSHS_NORMAL: u16 = 0;
    const DDSHS_EDIT: u16 = 1;
    const DDSHS_BLOCKCUR: u16 = 2;

    // Cast-valued macros in sounds.h and sis.h are not emitted by bindgen.
    const MENU_SOUND_ARROWS: u16 = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3);
    const MENU_SOUND_SELECT: u16 = 1 << 4;
    const MENU_SOUND_PAGEUP: u16 = 1 << 7;
    const MENU_SOUND_PAGEDOWN: u16 = 1 << 8;

    fn key(input: &InputSession, index: u32) -> bool {
        input.pulsed().menu[index as usize] != 0
    }

    struct NameCallbacks {
        captain: bool,
    }
    impl crate::ui::getchar::TextEntryCallbacks for NameCallbacks {
        fn changed(
            &mut self,
            entry: crate::ui::getchar::TextEntryView<'_>,
            cx: &mut Cx<'_>,
            _input: &InputSession,
        ) -> bool {
            draw_name_string(
                cx.kernel,
                cx.world,
                self.captain,
                entry.text,
                entry.cursor,
                DDSHS_EDIT | if entry.joystick { DDSHS_BLOCKCUR } else { 0 },
            )
        }
        fn frame(
            &mut self,
            _entry: crate::ui::getchar::TextEntryView<'_>,
            cx: &mut Cx<'_>,
            _io: &mut Io<'_>,
            _input: &InputSession,
        ) -> bool {
            cx.kernel.input_runtime().sleep(cx, ONE_SECOND / 30);
            true
        }
    }

    fn name_captain_or_ship(cx: &mut Cx<'_>, io: &mut Io<'_>, input: &InputSession, captain: bool) {
        let status = ContextLease::require(&cx.kernel.renderer, cx.kernel.status_context);
        let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
        set_flash_rect(
            &cx.kernel.sis_highlight,
            &screen,
            status.clip_rect(),
            Some(if captain {
                CAPTAIN_NAME_RECT
            } else {
                SHIP_NAME_RECT
            }),
        );
        let mut buffer = [0u8; SIS_NAME_SIZE];
        draw_name_string(cx.kernel, cx.world, captain, b"", 0, DDSHS_EDIT);
        draw_status_message(
            cx.kernel,
            cx.world,
            Some(cx.kernel.game_text(NAMING_STRING_BASE as usize)),
        );
        let accepted = crate::ui::getchar::edit_text(
            cx,
            io,
            input,
            buffer.len(),
            &mut buffer,
            0,
            &mut NameCallbacks { captain },
        );
        let setting = if captain {
            &mut cx.world.data.flagship.commander_name
        } else {
            &mut cx.world.data.flagship.ship_name
        };
        if accepted {
            let text = uqm_engine::strings::unicode::terminated_text(&buffer);
            setting.fill(0);
            let count = text.len().min(setting.len() - 1);
            setting[..count].copy_from_slice(&text[..count]);
        } else {
            buffer.copy_from_slice(setting);
        }
        set_menu_flash(cx.kernel, cx.screen_dimensions(), false);
        let text = uqm_engine::strings::unicode::terminated_text(&buffer);
        draw_name_string(cx.kernel, cx.world, captain, text, 0, DDSHS_NORMAL);
        if let Some(callback) = cx.kernel.naming_callback {
            callback(cx.kernel, cx.world, cx.screen_dimensions().0);
        }
    }

    struct SaveNameCallbacks {
        index: u16,
    }
    impl crate::ui::getchar::TextEntryCallbacks for SaveNameCallbacks {
        fn changed(
            &mut self,
            entry: crate::ui::getchar::TextEntryView<'_>,
            cx: &mut Cx<'_>,
            _input: &InputSession,
        ) -> bool {
            draw_save_name_string(
                cx.kernel,
                cx.world,
                entry.text,
                entry.cursor,
                DDSHS_EDIT | if entry.joystick { DDSHS_BLOCKCUR } else { 0 },
                self.index,
            )
        }
        fn frame(
            &mut self,
            _entry: crate::ui::getchar::TextEntryView<'_>,
            cx: &mut Cx<'_>,
            _io: &mut Io<'_>,
            _input: &InputSession,
        ) -> bool {
            cx.kernel.input_runtime().sleep(cx, ONE_SECOND / 30);
            true
        }
    }

    fn do_game_options(
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        solar: Option<SolarSnapshot>,
        state: &mut Game,
    ) -> bool {
        let runtime = cx.kernel.input_runtime();
        let input = runtime.input();
        if cx.world.activity() & CHECK_ABORT != 0
            || key(input, KEY_MENU_CANCEL)
            || (key(input, KEY_MENU_SELECT) && *state == Game::Exit)
        {
            return false;
        }
        if key(input, KEY_MENU_SELECT) {
            match *state {
                Game::Save | Game::Load => {
                    cx.kernel.sis_highlight.context.borrow_mut().take();
                    if pick_game(cx, io, solar, *state == Game::Save, false).completed() {
                        return false;
                    }
                    set_menu_flash(cx.kernel, cx.screen_dimensions(), false);
                }
                Game::Quit => {
                    if runtime.confirm_exit(cx) {
                        return false;
                    }
                }
                Game::Settings => {
                    settings_menu(cx, io);
                    choice::draw(cx, *state);
                }
                _ => {}
            }
        } else {
            choice::update(cx, input, state);
        }
        true
    }

    pub fn game_options(
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        solar: Option<&crate::planets::solar_system::SolarSystem>,
    ) -> OptionsOutcome {
        let solar = solar.map(|visit| visit.snapshot(cx.screen_dimensions()));
        let runtime = cx.kernel.input_runtime();
        let input = runtime.input();
        if cx.world.last_activity == CHECK_LOAD {
            choice::draw(cx, Game::Load);
            if !pick_game(cx, io, solar, false, true).completed() {
                cx.world.set_activity(cx.world.activity() | CHECK_ABORT);
            }
            return OptionsOutcome::Leave;
        }
        let mut state = Game::Save;
        choice::draw(cx, state);
        set_menu_flash(cx.kernel, cx.screen_dimensions(), false);
        input.set_menu_sounds(MENU_SOUND_ARROWS, MENU_SOUND_SELECT);
        io.observer
            .checkpoint(&uqm_engine::observe::CheckpointView::GameOptions(true));
        cx.run_input(io, true, |cx, io| {
            do_game_options(cx, io, solar, &mut state)
        });
        io.observer
            .checkpoint(&uqm_engine::observe::CheckpointView::GameOptions(false));
        cx.kernel.sis_highlight.context.borrow_mut().take();
        if cx.world.activity() & (CHECK_ABORT | CHECK_LOAD) == 0 {
            OptionsOutcome::Resume
        } else {
            OptionsOutcome::Leave
        }
    }

    fn feedback_setting(cx: &Cx<'_>, input: &InputSession, setting: Settings) {
        let text = setting_feedback(
            cx.kernel,
            cx.world.data.game.glob_flags,
            input.preferences().menu,
            setting,
        );
        draw_status_message(cx.kernel, cx.world, Some(&text));
    }

    fn setting_feedback(kernel: &Kernel, flags: u8, menu: i32, setting: Settings) -> Vec<u8> {
        let mut text = Vec::new();
        let option = match setting {
            Settings::Sound(_) => Some((0, SOUND_DISABLED)),
            Settings::Music(_) => Some((1, MUSIC_DISABLED)),
            Settings::CombatSpeed(_) => Some((2, CYBORG_ENABLED)),
            _ => None,
        };
        if let Some((offset, flag)) = option {
            text.extend_from_slice(kernel.game_text((OPTION_STRING_BASE + offset) as usize));
            text.push(b' ');
            let enabled = if flag == CYBORG_ENABLED {
                flags & flag != 0
            } else {
                flags & flag == 0
            };
            text.extend_from_slice(
                kernel.game_text((OPTION_STRING_BASE + if enabled { 4 } else { 3 }) as usize),
            );
            if offset == 2
                && menu == OPT_PC
                && matches!(
                    setting,
                    Settings::CombatSpeed(CombatSpeed::Double | CombatSpeed::Super)
                )
            {
                text.extend_from_slice(if setting == Settings::CombatSpeed(CombatSpeed::Double) {
                    b"+"
                } else {
                    b"++"
                });
            }
        } else if setting == Settings::Captain || setting == Settings::Flagship {
            text.extend_from_slice(kernel.game_text(NAMING_STRING_BASE as usize));
        }
        text.truncate(126);
        text
    }

    fn do_settings(
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        input: &InputSession,
        state: &mut Settings,
    ) -> bool {
        if cx.world.activity() & CHECK_ABORT != 0 {
            return false;
        }
        if key(input, KEY_MENU_CANCEL) || (key(input, KEY_MENU_SELECT) && *state == Settings::Exit)
        {
            return false;
        }
        if key(input, KEY_MENU_SELECT) {
            match *state {
                Settings::Sound(enabled) => {
                    crate::ui::settings::toggle_sound_effect(cx.world);
                    *state = Settings::Sound(!enabled);
                    choice::draw(cx, *state);
                }
                Settings::Music(enabled) => {
                    crate::ui::settings::toggle_music(cx.world);
                    *state = Settings::Music(!enabled);
                    choice::draw(cx, *state);
                }
                Settings::Captain | Settings::Flagship => {
                    name_captain_or_ship(cx, io, input, *state == Settings::Captain)
                }
                _ => {
                    let flags = &mut cx.world.data.game.glob_flags;
                    let speed = (*flags & COMBAT_SPEED_MASK) >> COMBAT_SPEED_SHIFT;
                    let next = if speed < (NUM_COMBAT_SPEEDS - 1) {
                        *flags |= CYBORG_ENABLED;
                        speed + 1
                    } else {
                        *flags &= !(CYBORG_ENABLED);
                        0
                    };
                    *flags = (*flags & !(COMBAT_SPEED_MASK)) | (next << COMBAT_SPEED_SHIFT);
                    *state = Settings::CombatSpeed(CombatSpeed::from_bits(next));
                    choice::draw(cx, *state);
                }
            }
            feedback_setting(cx, input, *state);
        } else if choice::update(cx, input, state) {
            feedback_setting(cx, input, *state);
        }
        true
    }

    fn settings_menu(cx: &mut Cx<'_>, io: &mut Io<'_>) {
        let runtime = cx.kernel.input_runtime();
        let input = runtime.input();
        let mut state = Settings::Sound(true);
        choice::draw(cx, state);
        feedback_setting(cx, input, state);
        cx.run_input(io, false, |cx, io| do_settings(cx, io, input, &mut state));
        draw_status_message(cx.kernel, cx.world, None);
    }
}

#[cfg(test)]
mod tests {
    use super::picker::MAX_SAVED_GAMES;
    use super::*;

    #[test]
    fn picker_pages_clamp_and_wrap_at_the_same_slots_as_c() {
        let left = |slot| picker_slot(slot, true, false, false, false);
        let right = |slot| picker_slot(slot, false, true, false, false);
        assert_eq!(left(0), 49);
        for slot in 1..=5 {
            assert_eq!(left(slot), 0);
        }
        assert_eq!(left(6), 1);
        assert_eq!(left(49), 44);
        assert_eq!(right(0), 5);
        assert_eq!(right(43), 48);
        for slot in 44..=48 {
            assert_eq!(right(slot), 49);
        }
        assert_eq!(right(49), 0);
    }

    #[test]
    fn picker_arrows_wrap_and_idle_keeps_selection() {
        for slot in 0..MAX_SAVED_GAMES as u8 {
            assert_eq!(
                picker_slot(slot, false, false, true, false),
                if slot == 0 { 49 } else { slot - 1 }
            );
            assert_eq!(
                picker_slot(slot, false, false, false, true),
                if slot == 49 { 0 } else { slot + 1 }
            );
            assert_eq!(picker_slot(slot, false, false, false, false), slot);
        }
    }

    #[test]
    fn simultaneous_picker_keys_keep_c_branch_priority() {
        assert_eq!(picker_slot(12, true, true, true, true), 7);
        assert_eq!(picker_slot(12, false, true, true, true), 17);
        assert_eq!(picker_slot(12, false, false, true, true), 11);
    }
}
