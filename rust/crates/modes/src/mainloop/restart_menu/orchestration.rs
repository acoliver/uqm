//! RestartMenu, TryStartGame, and StartGame orchestration.
//!
//! These functions replace the C `RestartMenu()`, `TryStartGame()`,
//! and `StartGame()` in restart.c:262-423.
//!
//! @plan PLAN-20260707-RESTARTMENU.P07
//! @requirement REQ-RM-007

use super::do_restart::DoRestartState;
use super::restart_ops::RestartMenuOps;
use super::types::RestartChoice;
use uqm_engine::graphics::{
    colormap::FADE_ALL_TO_BLACK, colormap::FADE_ALL_TO_WHITE, geometry::Color,
};
use uqm_engine::input::frames::MENU_SOUND_DOWN;
use uqm_engine::input::frames::MENU_SOUND_SELECT;
use uqm_engine::input::frames::MENU_SOUND_UP;
use uqm_engine::time::counter_abi::ONE_SECOND;

// ===========================================================================
//  Constants (from C headers)
// ===========================================================================

/// `CHECK_ABORT = MAKE_WORD(0, 1<<6) = 0x4000`.
const CHECK_ABORT: u16 = 0x4000;
/// `CHECK_LOAD = MAKE_WORD(0, 1<<4) = 0x1000`.
#[cfg(test)]
const CHECK_LOAD: u16 = 0x1000;
/// `CHECK_RESTART = MAKE_WORD(0, 1<<5) = 0x2000`.
#[cfg(test)]
const CHECK_RESTART: u16 = 0x2000;
/// `SUPER_MELEE = 0`.
#[cfg(test)]
const SUPER_MELEE: u16 = 0;
/// `WON_LAST_BATTLE = 5` (globdata.h activity enum).
const WON_LAST_BATTLE: u16 = 5;
/// `HUMAN_CONTROL = 1 << 0 = 1` (intel.h).
const HUMAN_CONTROL: u8 = 1;
/// `COMPUTER_CONTROL = (1<<1) | (1<<2) = 6` (intel.h).
const COMPUTER_CONTROL: u8 = 6;
/// `STANDARD_RATING = 1 << 4 = 16` (intel.h).
const STANDARD_RATING: u8 = 16;
/// `AWESOME_RATING = 1 << 6 = 64` (intel.h).
const AWESOME_RATING: u8 = 64;

// ===========================================================================
//  RestartMenu — restart.c:262-343
// ===========================================================================

/// Orchestrates the restart menu display, input loop, and cleanup.
///
/// Returns the actual admitted selection or the stop/attract outcome.
///
/// Matches `RestartMenu()` in restart.c:262-343.
///
/// @plan PLAN-20260707-RESTARTMENU.P07
/// @requirement REQ-RM-007
pub fn restart_menu_impl<O: RestartMenuOps + ?Sized>(
    ops: &mut O,
    menu_state: &mut DoRestartState,
) -> RestartChoice {
    let time_out: u32;

    // Reinit race queues (restart.c:264-265)
    ops.reinit_race_queues();
    ops.set_screen_context();

    // Set CHECK_ABORT during menu (restart.c:267)
    let activity = ops.get_current_activity();
    ops.set_current_activity(activity | CHECK_ABORT);

    // Utwig bomb self-destruct check (restart.c:268-281)
    let crew = ops.get_crew_enlisted();
    let bomb_on_ship = ops.get_utwig_bomb_on_ship();
    let bomb_used = ops.get_utwig_bomb();

    if crew == 0xFFFF && bomb_on_ship != 0 && bomb_used == 0 {
        // Player blew himself up with Utwig bomb
        ops.set_utwig_bomb_on_ship(0);

        let fade_result = ops.fade_screen(FADE_ALL_TO_WHITE, (ONE_SECOND / 8) as i16);
        ops.sleep_thread_until(fade_result.wrapping_add(ONE_SECOND / 60));

        ops.set_bg_color(Color::white_gray());
        ops.clear_drawable();
        ops.flush_color_xforms();

        time_out = ONE_SECOND / 8;
    } else {
        time_out = ONE_SECOND / 2;

        // Victory check (restart.c:288-296)
        let last_activity = ops.get_last_activity();
        if (last_activity & 0xFF) as u8 as u16 == WON_LAST_BATTLE {
            ops.set_current_activity(WON_LAST_BATTLE);
            ops.victory();
            ops.credits(true);
            ops.free_game_data();
            ops.set_current_activity(CHECK_ABORT);
        }
    }

    // Clear activity history (restart.c:298-299)
    ops.set_last_activity(0);
    ops.set_next_activity(0);

    // Fade to black (restart.c:302-304)
    let fade_result = ops.fade_screen(FADE_ALL_TO_BLACK, time_out as i16);
    ops.sleep_thread_until(fade_result);

    // Extra wait for utwig bomb path (restart.c:305-306)
    if time_out == ONE_SECOND / 8 {
        ops.sleep_thread(ONE_SECOND * 3);
    }

    // Load and draw menu graphic (restart.c:308-309)
    ops.load_menu_graphic();
    ops.draw_restart_menu_graphic();

    // Clear CHECK_ABORT and configure menu (restart.c:310-312)
    let activity = ops.get_current_activity();
    ops.set_current_activity(activity & !CHECK_ABORT);
    ops.set_menu_sounds(MENU_SOUND_UP | MENU_SOUND_DOWN, MENU_SOUND_SELECT);
    ops.set_default_menu_repeat_delay();

    // Reset menu for DoInput loop (restart.c:310-312)
    // Only reset initialized flag; cur_state is preserved across calls
    menu_state.initialized = false;
    menu_state.outcome = None;

    // Run the input loop (restart.c:313)
    ops.run_do_input(true, menu_state);

    // Cleanup (restart.c:315-322)
    ops.stop_music();
    ops.destroy_music();
    ops.flash_terminate();
    ops.destroy_menu_graphic();

    if ops.get_current_activity() & CHECK_ABORT != 0 {
        return RestartChoice::Quit;
    }
    let choice = menu_state
        .outcome
        .unwrap_or_else(|| panic!("restart input stopped without a selection or signal"));
    if choice == RestartChoice::Attract {
        return choice;
    }

    // Final fade and flush (restart.c:330-342)
    let fade_result = ops.fade_screen(FADE_ALL_TO_BLACK, (ONE_SECOND / 2) as i16);
    ops.sleep_thread_until(fade_result);
    ops.flush_color_xforms();
    ops.seed_random();

    choice
}

// ===========================================================================
//  TryStartGame — restart.c:355-387
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignOrigin {
    New,
    Load,
}

/// Startup policy carried from the menu to campaign initialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CampaignStart {
    pub choice: CampaignOrigin,
    pub scene_replaces_introduction: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOutcome {
    Campaign(CampaignStart),
    Attract,
    Quit,
}

/// Attempts to start or load a game via the restart menu.
///
/// Loops `RestartMenu` until the player starts/loads a game, plays
/// Super Melee, quits, or times out.
///
/// Returns a campaign policy, attract request, or quit outcome.
///
/// Matches `TryStartGame()` in restart.c:355-387.
///
/// @plan PLAN-20260707-RESTARTMENU.P07
/// @requirement REQ-RM-007
pub fn try_start_game_impl<O: RestartMenuOps + ?Sized>(ops: &mut O) -> StartOutcome {
    let mut menu_state = DoRestartState::default();

    // Save LastActivity, clear CurrentActivity (restart.c:360-361)
    let activity = ops.acknowledge_signals();
    ops.set_last_activity(activity);
    ops.set_current_activity(0);

    loop {
        match restart_menu_impl(ops, &mut menu_state) {
            choice @ (RestartChoice::New | RestartChoice::Load) => {
                return StartOutcome::Campaign(CampaignStart {
                    choice: if choice == RestartChoice::New {
                        CampaignOrigin::New
                    } else {
                        CampaignOrigin::Load
                    },
                    scene_replaces_introduction: menu_state.scene_replaces_introduction,
                })
            }
            RestartChoice::Melee => {
                ops.free_game_data();
                ops.melee();
                menu_state.initialized = false;
            }
            RestartChoice::Attract => {
                let fade_result = ops.fade_screen(FADE_ALL_TO_BLACK, (ONE_SECOND / 2) as i16);
                ops.sleep_thread_until(fade_result);
                return StartOutcome::Attract;
            }
            RestartChoice::Quit => return StartOutcome::Quit,
        }
    }
}

// ===========================================================================
//  StartGame — restart.c:390-423
// ===========================================================================

/// Game-start loop with the new-campaign presentation.
///
/// Returns the campaign policy, or `None` when the player quits.
///
/// Preserves the menu, timeout and control setup from `StartGame()` in
/// restart.c:390-423, including presentation cancellation and menu re-entry.
///
/// @plan PLAN-20260707-RESTARTMENU.P07
/// @requirement REQ-RM-007
pub fn start_game_impl<O: RestartMenuOps + ?Sized>(ops: &mut O) -> Option<CampaignStart> {
    loop {
        let start = match try_start_game_impl(ops) {
            StartOutcome::Campaign(start) => start,
            StartOutcome::Attract => {
                ops.set_current_activity(0);
                ops.splash_screen();
                ops.credits(false);
                if ops.get_current_activity() & CHECK_ABORT != 0 {
                    return None;
                }
                continue;
            }
            StartOutcome::Quit => return None,
        };
        play_campaign_introduction(ops, start);
        if ops.get_current_activity() & CHECK_ABORT == 0 {
            ops.set_player_control(0, HUMAN_CONTROL as u16 | STANDARD_RATING as u16);
            ops.set_player_control(1, COMPUTER_CONTROL as u16 | AWESOME_RATING as u16);
            return Some(start);
        }
    }
}

fn play_campaign_introduction(ops: &mut (impl RestartMenuOps + ?Sized), start: CampaignStart) {
    if start.choice == CampaignOrigin::New && !start.scene_replaces_introduction {
        ops.introduction();
    }
}

// ===========================================================================
//  Tests — Tier 1 (pure Rust, MockOps, no C linkage)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::super::restart_ops::RestartMenuOps;
    use super::*;
    use std::cell::Cell;
    use std::os::raw::{c_int, c_short};
    use uqm_engine::graphics::geometry::Color;

    // Re-use the MockOps pattern from do_restart tests
    struct MockOps {
        current_activity: Cell<u16>,
        music_loaded: Cell<bool>,
        last_activity: Cell<u16>,
        next_activity: Cell<u16>,
        crew_enlisted: Cell<u16>,
        utwig_bomb_on_ship: Cell<u8>,
        utwig_bomb: Cell<u8>,
        time_counter: Cell<u32>,
        do_input_activity_after: Cell<u16>,
        do_input_choice_after: Cell<Option<RestartChoice>>,
        // Tracking
        victory_called: Cell<bool>,
        introduction_calls: Cell<u32>,
        new_game: Cell<bool>,
        abort_introduction: Cell<bool>,
        credits_called: Cell<bool>,
        credits_victory: Cell<bool>,
        free_game_data_called: Cell<bool>,
        melee_called: Cell<bool>,
        input_callbacks: Cell<u32>,
        splash_called: Cell<bool>,
        player_control_0: Cell<u16>,
        player_control_1: Cell<u16>,
        fade_screen_type: Cell<u32>,
        first_fade_type: Cell<u32>,
        first_fade_recorded: Cell<bool>,
        set_bg_color_called: Cell<bool>,
        clear_drawable_called: Cell<bool>,
        seed_random_called: Cell<bool>,
    }

    impl MockOps {
        fn new() -> Self {
            Self {
                current_activity: Cell::new(0),
                music_loaded: Cell::new(false),
                last_activity: Cell::new(0),
                next_activity: Cell::new(0),
                crew_enlisted: Cell::new(0),
                utwig_bomb_on_ship: Cell::new(0),
                utwig_bomb: Cell::new(0),
                time_counter: Cell::new(100),
                do_input_activity_after: Cell::new(0),
                do_input_choice_after: Cell::new(None),
                victory_called: Cell::new(false),
                introduction_calls: Cell::new(0),
                new_game: Cell::new(true),
                abort_introduction: Cell::new(false),
                credits_called: Cell::new(false),
                credits_victory: Cell::new(false),
                free_game_data_called: Cell::new(false),
                melee_called: Cell::new(false),
                input_callbacks: Cell::new(0),
                splash_called: Cell::new(false),
                player_control_0: Cell::new(0),
                player_control_1: Cell::new(0),
                fade_screen_type: Cell::new(0),
                first_fade_type: Cell::new(0),
                first_fade_recorded: Cell::new(false),
                set_bg_color_called: Cell::new(false),
                clear_drawable_called: Cell::new(false),
                seed_random_called: Cell::new(false),
            }
        }
    }

    impl RestartMenuOps for MockOps {
        fn get_current_activity(&mut self) -> u16 {
            self.current_activity.get()
        }
        fn set_current_activity(&mut self, v: u16) {
            self.current_activity.set(v);
        }
        fn get_last_activity(&mut self) -> u16 {
            self.last_activity.get()
        }
        fn set_last_activity(&mut self, v: u16) {
            self.last_activity.set(v);
        }
        fn set_next_activity(&mut self, v: u16) {
            self.next_activity.set(v);
        }
        fn get_menu_input(&mut self) -> super::super::types::MenuInputState {
            Default::default()
        }
        fn get_time_counter(&mut self) -> u32 {
            self.time_counter.get()
        }
        fn get_utwig_bomb_on_ship(&mut self) -> u8 {
            self.utwig_bomb_on_ship.get()
        }
        fn set_utwig_bomb_on_ship(&mut self, v: u8) {
            self.utwig_bomb_on_ship.set(v);
        }
        fn get_utwig_bomb(&mut self) -> u8 {
            self.utwig_bomb.get()
        }
        fn get_crew_enlisted(&mut self) -> u16 {
            self.crew_enlisted.get()
        }
        fn set_game_paused(&mut self, _val: bool) {}
        fn reinit_race_queues(&mut self) {}
        fn set_screen_context(&mut self) {}
        fn fade_screen(&mut self, fade_type: u32, _duration: c_short) -> u32 {
            if !self.first_fade_recorded.get() {
                self.first_fade_type.set(fade_type);
                self.first_fade_recorded.set(true);
            }
            self.fade_screen_type.set(fade_type);
            200
        }
        fn sleep_thread_until(&mut self, _time: u32) {}
        fn sleep_thread(&mut self, _duration: u32) {}
        fn batch_graphics(&mut self) {}
        fn unbatch_graphics(&mut self) {}
        fn clear_drawable(&mut self) {
            self.clear_drawable_called.set(true);
        }
        fn flush_color_xforms(&mut self) {}
        fn screen_transition(&mut self, _a: c_int) {}
        fn set_bg_color(&mut self, _color: Color) {
            self.set_bg_color_called.set(true);
        }
        fn seed_random(&mut self) {
            self.seed_random_called.set(true);
        }
        fn load_menu_graphic(&mut self) {}
        fn destroy_menu_graphic(&mut self) {}
        fn draw_restart_menu_graphic(&mut self) {}
        fn draw_restart_menu_state(&mut self, _state: u8) {}
        fn set_menu_sounds(&mut self, _s0: u16, _s1: u16) {}
        fn set_default_menu_repeat_delay(&mut self) {}
        fn set_transition_source_null(&mut self) {}
        fn run_do_input(&mut self, _reset_input: bool, state: &mut DoRestartState) {
            self.input_callbacks.set(self.input_callbacks.get() + 1);
            // Simulate DoInput setting activity via user selection.
            // For new game (IN_INTERPLANETARY), DoRestart also sets
            // LastActivity = CHECK_LOAD | CHECK_RESTART.
            let new_activity = self.do_input_activity_after.get();
            self.current_activity.set(new_activity);
            state.outcome = Some(self.do_input_choice_after.get().unwrap_or_else(|| {
                if new_activity & CHECK_ABORT != 0 {
                    RestartChoice::Quit
                } else if new_activity == 4 {
                    if self.new_game.get() {
                        RestartChoice::New
                    } else {
                        RestartChoice::Load
                    }
                } else {
                    RestartChoice::Melee
                }
            }));
            if new_activity == 4 {
                // IN_INTERPLANETARY
                self.last_activity.set(
                    CHECK_LOAD
                        | if self.new_game.get() {
                            CHECK_RESTART
                        } else {
                            0
                        },
                );
            }
        }
        fn has_menu_music(&mut self) -> bool {
            self.music_loaded.get()
        }
        fn load_menu_music(&mut self) -> bool {
            false
        }
        fn play_music(&mut self) {}
        fn stop_music(&mut self) {}
        fn destroy_music(&mut self) {
            self.music_loaded.set(false);
        }
        fn fade_music(&mut self, _end_vol: u8, _time_interval: c_short) -> u32 {
            200
        }
        fn create_flash_overlay(&mut self) {}
        fn flash_process(&mut self) {}
        fn flash_pause(&mut self) {}
        fn flash_continue(&mut self) {}
        fn flash_start(&mut self) {}
        fn flash_terminate(&mut self) {}
        fn flash_set_merge_factors(&mut self, _a: c_int, _b: c_int, _c: c_int) {}
        fn flash_set_speed(&mut self, _a: u32, _b: u32, _c: u32, _d: u32) {}
        fn flash_set_frame_time(&mut self, _t: u32) {}
        fn flash_set_state_fade_in(&mut self, _duration: u32) {}
        fn melee(&mut self) {
            self.melee_called.set(true);
        }
        fn setup_menu(&mut self) {}
        fn free_game_data(&mut self) {
            self.free_game_data_called.set(true);
        }
        fn credits(&mut self, victory: bool) {
            self.credits_called.set(true);
            self.credits_victory.set(victory);
        }
        fn victory(&mut self) {
            self.victory_called.set(true);
        }
        fn introduction(&mut self) {
            self.introduction_calls
                .set(self.introduction_calls.get() + 1);
            if self.abort_introduction.get() {
                self.current_activity.set(CHECK_ABORT);
                self.do_input_activity_after.set(CHECK_ABORT);
            }
        }
        fn splash_screen(&mut self) {
            self.splash_called.set(true);
            // After splash, simulate user quitting on next menu
            self.do_input_activity_after.set(CHECK_ABORT);
            self.do_input_choice_after.set(None);
        }
        fn do_popup_window_msg(&mut self, _string_id: u16) {}
        fn set_player_control(&mut self, player: u8, control: u16) {
            if player == 0 {
                self.player_control_0.set(control);
            } else {
                self.player_control_1.set(control);
            }
        }
    }

    // ---- restart_menu_impl tests -----------------------------------------

    #[test]
    fn restart_menu_new_game_returns_true() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after
            .set(in_interplanetary_activity());

        let mut state = DoRestartState::default();
        let result = restart_menu_impl(&mut ops, &mut state);

        assert_eq!(result, RestartChoice::New);
        assert!(ops.seed_random_called.get());
    }

    #[test]
    fn restart_menu_super_melee_returns_false() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(SUPER_MELEE);

        let mut state = DoRestartState::default();
        let result = restart_menu_impl(&mut ops, &mut state);

        assert_eq!(result, RestartChoice::Melee);
    }

    #[test]
    fn restart_menu_quit_returns_false() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(CHECK_ABORT);

        let mut state = DoRestartState::default();
        let result = restart_menu_impl(&mut ops, &mut state);

        assert_eq!(result, RestartChoice::Quit);
    }

    #[test]
    fn restart_menu_timeout_returns_false() {
        let mut ops = MockOps::new();
        ops.do_input_choice_after.set(Some(RestartChoice::Attract));

        let mut state = DoRestartState::default();
        let result = restart_menu_impl(&mut ops, &mut state);

        assert_eq!(result, RestartChoice::Attract);
    }

    #[test]
    fn restart_menu_utwig_bomb_path_sets_bg_color() {
        let mut ops = MockOps::new();
        ops.crew_enlisted.set(0xFFFF);
        ops.utwig_bomb_on_ship.set(1);
        ops.utwig_bomb.set(0);
        ops.do_input_activity_after.set(4); // IN_INTERPLANETARY

        let mut state = DoRestartState::default();
        let _ = restart_menu_impl(&mut ops, &mut state);

        assert_eq!(ops.first_fade_type.get(), FADE_ALL_TO_WHITE);
        assert!(
            ops.set_bg_color_called.get(),
            "bg color should be set for utwig bomb path"
        );
        assert!(
            ops.clear_drawable_called.get(),
            "drawable should be cleared"
        );
        assert_eq!(
            ops.utwig_bomb_on_ship.get(),
            0,
            "bomb on ship should be cleared"
        );
    }

    #[test]
    fn restart_menu_victory_path_calls_victory_and_credits() {
        let mut ops = MockOps::new();
        ops.last_activity.set(WON_LAST_BATTLE);
        ops.do_input_activity_after.set(4); // IN_INTERPLANETARY

        let mut state = DoRestartState::default();
        let _ = restart_menu_impl(&mut ops, &mut state);

        assert!(ops.victory_called.get(), "Victory should be called");
        assert!(ops.credits_called.get(), "Credits should be called");
        assert!(
            ops.credits_victory.get(),
            "Credits should be called with victory=true"
        );
        assert!(
            ops.free_game_data_called.get(),
            "FreeGameData should be called"
        );
    }

    // ---- try_start_game_impl tests ---------------------------------------

    #[test]
    fn try_start_game_succeeds() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(4); // IN_INTERPLANETARY → started

        let result = try_start_game_impl(&mut ops);
        assert!(
            matches!(result, StartOutcome::Campaign(_)),
            "a started game returns its startup policy"
        );
    }

    #[test]
    fn try_start_game_quit_returns_false() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(CHECK_ABORT);

        let result = try_start_game_impl(&mut ops);
        assert_eq!(result, StartOutcome::Quit);
    }

    #[test]
    fn try_start_game_timeout_returns_false() {
        let mut ops = MockOps::new();
        ops.do_input_choice_after.set(Some(RestartChoice::Attract));

        let result = try_start_game_impl(&mut ops);
        assert_eq!(result, StartOutcome::Attract);
    }

    // ---- start_game_impl tests -------------------------------------------

    #[test]
    fn new_game_plays_introduction_before_lifecycle_handoff() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(4);

        assert!(start_game_impl(&mut ops).is_some());
        assert_eq!(ops.current_activity.get(), 4);
        assert_eq!(ops.last_activity.get(), CHECK_LOAD | CHECK_RESTART);
        assert_eq!(ops.introduction_calls.get(), 1);
        assert_eq!(
            ops.input_callbacks.get(),
            1,
            "the menu callback runs once before the introduction"
        );
        assert_eq!(
            ops.player_control_0.get(),
            u16::from(HUMAN_CONTROL | STANDARD_RATING)
        );
        assert_eq!(
            ops.player_control_1.get(),
            u16::from(COMPUTER_CONTROL | AWESOME_RATING)
        );
    }

    #[test]
    fn declared_start_scene_reaches_lifecycle_without_consuming_input_in_introduction() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(4);
        ops.last_activity.set(CHECK_LOAD | CHECK_RESTART);
        play_campaign_introduction(
            &mut ops,
            CampaignStart {
                choice: CampaignOrigin::New,
                scene_replaces_introduction: true,
            },
        );
        assert_eq!(ops.introduction_calls.get(), 0);
        assert_eq!(ops.input_callbacks.get(), 0);
    }

    #[test]
    fn loaded_game_does_not_play_introduction() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(4);
        ops.new_game.set(false);
        assert!(start_game_impl(&mut ops).is_some());
        assert_eq!(ops.introduction_calls.get(), 0);
    }

    #[test]
    fn aborted_introduction_returns_to_menu_before_quitting() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(4);
        ops.abort_introduction.set(true);
        assert!(start_game_impl(&mut ops).is_none());
        assert_eq!(ops.introduction_calls.get(), 1);
        assert_eq!(ops.input_callbacks.get(), 2);
    }

    #[test]
    fn start_game_sets_player_controls() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(4); // IN_INTERPLANETARY
        ops.last_activity.set(0); // No CHECK_RESTART → loaded game

        let result = start_game_impl(&mut ops);
        assert!(
            result.is_some(),
            "accepted selection returns its campaign policy"
        );
        assert_eq!(
            ops.player_control_0.get(),
            (HUMAN_CONTROL as u16) | (STANDARD_RATING as u16)
        );
        assert_eq!(
            ops.player_control_1.get(),
            (COMPUTER_CONTROL as u16) | (AWESOME_RATING as u16)
        );
    }

    #[test]
    fn start_game_quit_returns_false() {
        let mut ops = MockOps::new();
        ops.do_input_activity_after.set(CHECK_ABORT);

        let result = start_game_impl(&mut ops);
        assert!(result.is_none(), "quit cannot start a campaign");
    }

    #[test]
    fn start_game_timeout_shows_splash_and_credits() {
        let mut ops = MockOps::new();
        ops.do_input_choice_after.set(Some(RestartChoice::Attract)); // Timeout

        let result = start_game_impl(&mut ops);
        assert!(result.is_none(), "attract returns to menu before quit");
        assert!(
            ops.splash_called.get(),
            "splash should be called on timeout"
        );
        assert!(ops.credits_called.get(), "credits(false) should be called");
    }

    /// Helper: IN_INTERPLANETARY activity value (4) as used in restart.c.
    const fn in_interplanetary_activity() -> u16 {
        4
    }
}
