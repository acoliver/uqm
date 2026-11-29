use super::tests::{key_event, text, Driver, TestPad};
use super::*;
#[test]
fn cancelled_or_invalid_rebinding_leaves_live_and_saved_alternates_unchanged() {
    let input = InputSession::default();
    let mut bindings = Bindings::default();
    bindings.put_string("keys.1.up.1", "key Up");
    install_controls(&input, &mut bindings, None, None);
    assert!(!rebind_input_state(&input, &mut bindings, 0, 0, 0, || {
        false
    }));
    assert_eq!(control_name(&input, 0, 0, 0), "Up");
    assert_eq!(bindings.string("keys.1.up.1").as_deref(), Some("key Up"));
    assert!(!rebind_input_state(&input, &mut bindings, 0, 0, 0, || {
        input.vcontrol(|vc| {
            vc.set_last_gesture(Gesture::JoyButton {
                port: 7,
                button: 99,
            })
        });
        true
    }));
    assert_eq!(control_name(&input, 0, 0, 0), "Up");
    assert_eq!(bindings.string("keys.1.up.1").as_deref(), Some("key Up"));
    process_input_event(
        &input,
        crate::host::platform(),
        &key_event(true, sdl2_keys::SDLK_UP, false, false),
    );
    assert_eq!(input.immediate().key[0][0] & 0xff, 1);
}

#[test]
fn sessions_keep_bindings_text_and_repeat_edges_independent() {
    let first = Driver::new();
    let second = Driver::new();
    first.bind_menu(32, 0);
    second.bind_menu(97, 0);
    first.controls.enter_character_mode();
    process_input_event(&first.controls, crate::host::platform(), &text("é"));
    process_input_event(
        &second.controls,
        crate::host::platform(),
        &key_event(true, 97, false, false),
    );
    assert_eq!(first.controls.next_character(), u32::from('é'));
    assert_eq!(second.controls.next_character(), 0);
    assert_eq!(first.menu(0), 0);
    assert_eq!(second.menu(0) & 0xff, 1);
    first
        .controls
        .configure_repeat(1, 2, 1, false, u32::MAX - 2);
    second
        .controls
        .configure_repeat(1, 2, 1, false, u32::MAX - 2);
    let keys = second.controls.immediate();
    second.controls.advance(keys, keys, u32::MAX - 2);
    assert_eq!(second.controls.pulsed().menu[0] & 0xff, 1);
    assert_eq!(second.controls.pulsed().menu[0], 0x101);
    assert_eq!(first.controls.pulsed().menu[0], 0);
    second.controls.begin_input_frame();
    assert_eq!(second.menu(0), 1);
    for (now, expected) in [(u32::MAX - 1, 0), (u32::MAX, 1), (0, 1)] {
        let keys = second.controls.immediate();
        second.controls.advance(keys, keys, now);
        assert_eq!(second.controls.pulsed().menu[0], expected, "tick {now}");
        assert_eq!(first.controls.pulsed().menu[0], 0);
    }
    process_input_event(
        &second.controls,
        crate::host::platform(),
        &key_event(false, 97, false, false),
    );
    let keys = second.controls.immediate();
    second.controls.advance(keys, keys, 1);
    assert_eq!(second.controls.pulsed().menu[0], 0);
    assert_eq!(first.controls.pulsed().menu[0], 0);
}

#[test]
fn instance_reuse_starts_neutral_and_detach_preserves_other_sources() {
    let input = InputSession::default();
    let mut bindings = Bindings::default();
    bindings.put_string("keys.1.up.1", "joystick 0 button 0");
    bindings.put_string("keys.1.up.2", "key Space");
    install_controls(&input, &mut bindings, None, None);
    let pad = || {
        Box::new(TestPad(crate::host::JoystickInfo {
            instance: 45,
            name: "Pad".into(),
            axes: 1,
            buttons: 1,
            hats: 1,
        }))
    };
    input.register_device(pad());
    process_input_event(
        &input,
        crate::host::platform(),
        &key_event(true, 32, false, false),
    );
    process_input_event(
        &input,
        crate::host::platform(),
        &HostEvent::JoyButton {
            port: 45,
            button: 0,
            down: true,
        },
    );
    assert_eq!(input.immediate().key[0][0] & 0xff, 2);
    process_input_event(
        &input,
        crate::host::platform(),
        &HostEvent::JoyRemoved { instance: 45 },
    );
    assert_eq!(input.immediate().key[0][0] & 0xff, 1);
    process_input_event(
        &input,
        crate::host::platform(),
        &key_event(false, 32, false, false),
    );
    input.begin_input_frame();
    assert_eq!(input.immediate().key[0][0], 0);
    process_input_event(
        &input,
        crate::host::platform(),
        &HostEvent::JoyButton {
            port: 45,
            button: 0,
            down: true,
        },
    );
    assert_eq!(input.immediate().key[0][0], 0);
    input.register_device(pad());
    assert_eq!(input.immediate().key[0][0], 0);
    process_input_event(
        &input,
        crate::host::platform(),
        &HostEvent::JoyButton {
            port: 45,
            button: 0,
            down: true,
        },
    );
    assert_eq!(input.immediate().key[0][0], 1);
}

#[test]
fn accepted_rebinding_releases_the_old_held_gesture_before_removing_it() {
    let input = InputSession::default();
    let mut bindings = Bindings::default();
    bindings.put_string("keys.1.up.1", "key Up");
    install_controls(&input, &mut bindings, None, None);
    let deliver = |key, down| {
        process_input_event(
            &input,
            crate::host::platform(),
            &key_event(down, key, false, false),
        )
    };
    deliver(sdl2_keys::SDLK_UP, true);
    assert_eq!(input.immediate().key[0][0] & 0xff, 1);
    assert!(rebind_input_state(&input, &mut bindings, 0, 0, 0, || {
        deliver(32, true);
        true
    }));
    deliver(sdl2_keys::SDLK_UP, false);
    deliver(32, false);
    input.begin_input_frame();
    assert_eq!(input.immediate().key[0][0], 0);
    deliver(32, true);
    assert_eq!(input.immediate().key[0][0] & 0xff, 1);
    assert_eq!(bindings.string("keys.1.up.1").as_deref(), Some("key Space"));
}

#[test]
fn retirement_resets_transients_and_old_text_scopes_do_not_disable_a_new_session() {
    let input = InputSession::default();
    let mut bindings = Bindings::default();
    install_controls(&input, &mut bindings, None, None);
    input.set_player_control(0, 4);
    input.set_paused(true);
    input.set_exit_requested(true);
    input.set_menu_sounds(15, 16);
    input.set_menu_key(5, true);
    input.advance(input.immediate(), input.immediate(), 0);
    let mode = input.character_mode();
    let capture = std::rc::Rc::new(());
    let weak = std::rc::Rc::downgrade(&capture);
    input.install_callback(super::super::session::InputFrameHook::new(move |_, _| {
        let _ = &capture;
    }));
    let scope = input.scoped_callback(None);
    process_input_event(
        &input,
        crate::host::platform(),
        &HostEvent::MouseButton { down: true },
    );
    assert!(input.driver.borrow().applied_character_mode);
    uninit_input(&input, crate::host::platform());
    assert!(weak.upgrade().is_none());
    assert_eq!(
        input.immediate(),
        super::super::frames::InputState::default()
    );
    assert_eq!(input.current(), super::super::frames::InputState::default());
    assert_eq!(input.pulsed(), super::super::frames::InputState::default());
    assert!(!input.paused());
    assert!(!input.exit_requested());
    assert!(!input.mouse_button_down());
    assert_eq!(input.player_controls()[0], 4);
    assert_eq!(input.menu_sounds(), (0, 0));
    assert!(!input.driver.borrow().applied_character_mode);
    install_controls(&input, &mut bindings, None, None);
    let new_mode = input.character_mode();
    drop(mode);
    drop(scope);
    assert!(input.driver.borrow().character_mode);
    drop(new_mode);
    assert!(!input.driver.borrow().character_mode);
}
