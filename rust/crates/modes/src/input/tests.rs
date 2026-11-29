use super::*;
use uqm_engine::input::frames::*;
use uqm_engine::{battle::Battle, Game};

#[test]
#[serial_test::serial]
fn live_sampling_repeat_and_flush_preserve_the_supplied_controls() {
    let mut game = Game::new();
    let input = InputSession::default();
    let other = InputSession::default();
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    // FlushInput's VControl_ResetInput zeroes only bound control words, so
    // every key this test presses is bound as it is in the game.
    input.vcontrol(|vc| {
        for (keycode, key) in [(13, KEY_MENU_SELECT), (112, KEY_PAUSE), (27, KEY_EXIT)] {
            assert!(vc.add_key_binding(keycode, Target::Menu(key as usize)));
        }
    });
    set_menu_repeat_delay(&input, 7, 21, 7, 1);
    assert_eq!(input.repeat_config(), (7, 21, 7, true));
    reset_key_repeat(&input);
    assert_eq!(input.repeat_config(), (7, 21, 7, true));
    assert_eq!(any_button_press(&mut cx, &input, 0), 0);
    input.set_menu_key(KEY_MENU_SELECT as usize, true);
    assert_eq!(any_button_press(&mut cx, &input, 0), 1);
    assert_eq!(input.current().menu[KEY_MENU_SELECT as usize], 1);
    assert_eq!(input.pulsed().menu[KEY_MENU_SELECT as usize], 1);
    assert_eq!(other.current(), InputState::default());
    flush_input(&input);
    assert_eq!(input.immediate(), InputState::default());
    assert_eq!(input.current().menu[KEY_MENU_SELECT as usize], 1);
    assert_eq!(input.pulsed(), InputState::default());
    assert_eq!(any_button_press(&mut cx, &input, 0), 0);
    assert_eq!(input.current(), InputState::default());
    assert_eq!(input.repeat_config(), (7, 21, 7, true));

    input.set_menu_key(KEY_PAUSE as usize, true);
    input.set_menu_key(KEY_EXIT as usize, true);
    update_input_state(&mut cx, &input);
    assert!(input.paused());
    assert!(input.exit_requested());
    assert!(!other.paused());
    assert!(!other.exit_requested());
    input.set_exit_requested(false);
    flush_input(&input);
    // A pause cannot display without an activity frame; sampling still proceeds.
    update_input_state(&mut cx, &input);
    assert_eq!(input.current(), InputState::default());
    input.set_paused(false);
}

#[test]
fn menu_sound_bits_keep_delete_and_backspace_in_the_shared_slot() {
    for (bit, key) in [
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
        KEY_MENU_BACKSPACE,
    ]
    .into_iter()
    .enumerate()
    {
        let mut state = InputState::default();
        state.menu[key as usize] = 0x101;
        assert_eq!(live::menu_sound_flags(&state), 1 << bit.min(9));
    }
    let mut state = InputState::default();
    state.menu[KEY_PAUSE as usize] = 1;
    state.menu[KEY_EXIT as usize] = 1;
    assert_eq!(live::menu_sound_flags(&state), 0);
}
