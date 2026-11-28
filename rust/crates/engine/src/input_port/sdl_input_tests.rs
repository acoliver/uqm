use super::*;
use serial_test::serial;

#[test]
fn character_buffer_decodes_the_original_sdl2_sequences() {
    let mut buffer = CharacterBuffer::new();
    buffer.text_input("Aé水😀B\0".as_bytes());
    assert_eq!(buffer.last, u32::from('B'));
    for expected in [
        u32::from('A'),
        u32::from('é'),
        u32::from('水'),
        0xfffd,
        u32::from('B'),
        0,
    ] {
        assert_eq!(buffer.next(), expected);
    }
    buffer.text_input("😀é水Z\0".as_bytes());
    assert_eq!(buffer.next(), 0xfffd);
    assert_eq!(buffer.next(), u32::from('Z'));
    assert_eq!(buffer.next(), 0);
}

#[test]
fn character_buffer_keeps_255_chars_drops_overflow_and_wraps() {
    let mut buffer = CharacterBuffer::new();
    for _ in 0..255 {
        buffer.text_input(b"a\0");
    }
    buffer.text_input(b"b\0");
    assert_eq!(buffer.last, u32::from('a'));
    assert_eq!(buffer.next(), u32::from('a'));
    buffer.text_input(b"c\0");
    assert_eq!(buffer.last, u32::from('c'));
    for _ in 0..254 {
        assert_eq!(buffer.next(), u32::from('a'));
    }
    assert_eq!(buffer.next(), u32::from('c'));
    assert_eq!(buffer.next(), 0);
    buffer.clear();
    assert_eq!(buffer.next(), 0);
    assert_eq!(buffer.last, 0);
}

fn key_event(down: bool, key: i32, numlock: bool, repeat: bool) -> HostEvent {
    if down {
        HostEvent::KeyDown {
            key,
            numlock,
            repeat,
        }
    } else {
        HostEvent::KeyUp { key, numlock }
    }
}

fn mouse(down: bool) -> HostEvent {
    HostEvent::MouseButton { down }
}

fn text(text: &str) -> HostEvent {
    HostEvent::TextInput(text.to_owned())
}

/// A driver with fresh state whose controls are bound as the resources say.
struct Driver {
    controls: InputSession,
}

impl Driver {
    fn new() -> Self {
        let controls = InputSession::default();
        install_controls(&controls, &mut Bindings::default(), None, None);
        Self { controls }
    }

    fn menu(&self, index: usize) -> i32 {
        self.controls.immediate().menu[index]
    }

    fn bind_menu(&self, sym: i32, index: usize) {
        self.controls
            .vcontrol(|vc| vc.add_key_binding(sym, Target::Menu(index)));
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        uninit_input(&self.controls);
    }
}

#[test]
#[serial]
fn character_modes_defer_sdl_changes_to_events_and_clear_input() {
    let driver = Driver::new();
    driver.bind_menu(32, 0);
    process_input_event(&driver.controls, &key_event(true, 32, false, false));
    assert_eq!(driver.menu(0), 0x101);
    driver.controls.enter_character_mode();
    assert_eq!(driver.menu(0), 0, "entering releases the controls");
    assert!(driver.controls.driver.borrow_mut().character_mode);
    assert!(!driver.controls.driver.borrow_mut().applied_character_mode);
    process_input_event(&driver.controls, &text("é水"));
    assert!(driver.controls.driver.borrow_mut().applied_character_mode);
    assert_eq!(driver.controls.next_character(), u32::from('é'));
    assert_eq!(driver.controls.next_character(), u32::from('水'));
    assert_eq!(driver.controls.next_character(), 0);
    assert_eq!(driver.controls.last_character(), u32::from('水'));
    driver.controls.exit_character_mode();
    assert_eq!(driver.controls.last_character(), 0);
    assert!(!driver.controls.driver.borrow_mut().character_mode);
    assert!(driver.controls.driver.borrow_mut().applied_character_mode);
    process_input_event(&driver.controls, &mouse(false));
    assert!(!driver.controls.driver.borrow_mut().applied_character_mode);
}

#[test]
#[serial]
fn numlock_keypad_characters_bypass_controls_only_in_character_mode() {
    let driver = Driver::new();
    let key = sdl2_keys::SDLK_KP_1;
    driver.bind_menu(key, 0);
    let down = key_event(true, key, true, false);
    driver.controls.enter_character_mode();
    process_input_event(&driver.controls, &down);
    assert_eq!(driver.menu(0), 0);
    driver.controls.exit_character_mode();
    process_input_event(&driver.controls, &down);
    assert_eq!(driver.menu(0) & 0xff, 1);
    driver.controls.reset_controls();
    driver.controls.enter_character_mode();
    process_input_event(&driver.controls, &key_event(true, key, false, false));
    assert_eq!(driver.menu(0) & 0xff, 1, "without NumLock it is a control");
    driver.controls.reset_controls();
    let enter = key_event(true, sdl2_keys::SDLK_KP_ENTER, true, false);
    assert!(!is_numpad_character(&enter, true));
    assert!(is_numpad_character(&down, true));
    assert!(!is_numpad_character(&down, false));
}

#[test]
#[serial]
fn input_gate_mouse_buttons_frame_start_and_reset() {
    let driver = Driver::new();
    process_input_event(&driver.controls, &mouse(true));
    assert!(driver.controls.mouse_button_down());
    process_input_event(&driver.controls, &mouse(false));
    assert!(!driver.controls.mouse_button_down());
    driver.bind_menu(32, 0);
    process_input_event(&driver.controls, &key_event(true, 32, false, false));
    assert_eq!(driver.menu(0), 0x101);
    process_input_event(&driver.controls, &key_event(true, 32, false, true));
    assert_eq!(driver.menu(0), 0x101, "a repeat is not another press");
    driver.controls.begin_input_frame();
    assert_eq!(driver.menu(0), 1);
    driver
        .controls
        .driver
        .borrow_mut()
        .characters
        .text_input(b"x\0");
    driver.controls.reset_controls();
    assert_eq!(driver.menu(0), 0);
    assert_eq!(driver.controls.next_character(), 0);
    assert_eq!(driver.controls.last_character(), 0);
}

#[test]
#[serial]
fn joystick_events_drive_bindings_and_only_deliberate_moves_become_gestures() {
    let driver = Driver::new();
    driver
        .controls
        .register_device(Box::new(TestPad(crate::host::JoystickInfo {
            instance: 0,
            name: "Pad".into(),
            axes: 1,
            buttons: 2,
            hats: 1,
        })));
    driver.controls.vcontrol(|vc| {
        vc.bind(Gesture::JoyButton { port: 0, button: 1 }, Target::Menu(3));
        vc.bind(
            Gesture::JoyAxis {
                port: 0,
                axis: 0,
                polarity: -1,
            },
            Target::Menu(4),
        );
    });
    let button = |down| HostEvent::JoyButton {
        port: 0,
        button: 1,
        down,
    };
    let axis = |value| HostEvent::JoyAxis {
        port: 0,
        axis: 0,
        value,
    };
    process_input_event(&driver.controls, &button(true));
    assert_eq!(driver.menu(3), 1);
    assert_eq!(
        driver.controls.vcontrol(|vc| vc.last_gesture()),
        Some(Gesture::JoyButton { port: 0, button: 1 })
    );
    process_input_event(&driver.controls, &button(false));
    assert_eq!(driver.menu(3), 0);
    driver.controls.vcontrol(|vc| vc.clear_gesture());
    process_input_event(&driver.controls, &axis(-12000));
    assert_eq!(driver.menu(4), 1, "past the dead zone it drives the word");
    assert_eq!(driver.controls.vcontrol(|vc| vc.last_gesture()), None);
    process_input_event(&driver.controls, &axis(-20000));
    assert_eq!(
        driver.controls.vcontrol(|vc| vc.last_gesture()),
        Some(Gesture::JoyAxis {
            port: 0,
            axis: 0,
            polarity: -1
        })
    );
}

#[test]
#[serial]
fn resource_controls_register_menu_alternates_templates_and_removal() {
    let mut bindings = Bindings::default();
    bindings.put_string("menu.pause.1", "key Space");
    bindings.put_string("menu.pause.2", "key Return");
    bindings.put_string("menu.pause.4", "key Escape");
    bindings.put_string(
        "keys.1.name",
        "a name longer than twenty nine bytes is truncated",
    );
    bindings.put_string("keys.1.up.1", "key Up");
    bindings.put_string("keys.1.up.2", "key w");
    let driver = Driver::new();
    install_controls(&driver.controls, &mut bindings, None, None);
    assert_eq!(
        DriverState::control_index(1, 6, 1),
        Some(((FLIGHT_KEYS + 6) * ALTERNATES) + 1)
    );
    for (template, control, alternate) in [(-1, 0, 0), (6, 0, 0), (0, 7, 0), (0, 0, 2)] {
        assert_eq!(
            DriverState::control_index(template, control, alternate),
            None
        );
    }
    let names = input_templates(&driver.controls);
    assert_eq!(names[0].to_bytes(), b"a name longer than twenty nin");
    assert!(names[1].is_empty());
    process_input_event(&driver.controls, &key_event(true, 32, false, false));
    assert_eq!(driver.menu(0) & 0xff, 1);
    process_input_event(&driver.controls, &key_event(true, 27, false, false));
    assert_eq!(
        driver.menu(0) & 0xff,
        1,
        "the alternate after a gap is not loaded"
    );
    process_input_event(
        &driver.controls,
        &key_event(true, sdl2_keys::SDLK_UP, false, false),
    );
    assert_eq!(driver.controls.immediate().key[0][0] & 0xff, 1);
    assert_eq!(control_name(&driver.controls, 0, 0, 1), "w");
    assert_eq!(control_name(&driver.controls, 5, 0, 0), "");
    remove_input_state(&driver.controls, &mut bindings, 0, 0, 1);
    assert!(!bindings.has_key("keys.1.up.2"));
    assert_eq!(control_name(&driver.controls, 0, 0, 1), "");
    driver.controls.vcontrol(|vc| vc.reset_states());
    process_input_event(
        &driver.controls,
        &key_event(true, i32::from(b'w'), false, false),
    );
    assert_eq!(driver.controls.immediate().key[0][0], 0, "no longer bound");
    drop(driver);
}

#[test]
#[serial]
fn rebinding_waits_for_a_gesture_then_binds_and_saves_it() {
    let mut bindings = Bindings::default();
    bindings.put_string("keys.1.up.1", "key Up");
    let driver = Driver::new();
    install_controls(&driver.controls, &mut bindings, None, None);
    let mut polls = 0;
    rebind_input_state(&driver.controls, &mut bindings, 0, 0, 0, || {
        polls += 1;
        if polls == 3 {
            process_input_event(&driver.controls, &key_event(true, 32, false, false));
        }
        true
    });
    assert_eq!(polls, 3);
    assert_eq!(control_name(&driver.controls, 0, 0, 0), "Space");
    let key = flight_key(0, "up", 0);
    assert_eq!(
        bindings.string(key.to_str().unwrap()).as_deref(),
        Some("key Space")
    );
    process_input_event(&driver.controls, &key_event(true, 32, false, false));
    assert_eq!(driver.controls.immediate().key[0][0] & 0xff, 1);
    process_input_event(
        &driver.controls,
        &key_event(true, sdl2_keys::SDLK_UP, false, false),
    );
    assert_eq!(
        driver.controls.immediate().key[0][0] & 0xff,
        1,
        "the old key no longer drives it"
    );
    drop(driver);
}

#[test]
#[serial]
fn interrogation_formats_each_gesture_kind() {
    let driver = Driver::new();
    {
        let mut state = driver.controls.driver.borrow_mut();
        state.configured[0] = Some(Gesture::JoyButton { port: 2, button: 3 });
        state.configured[1] = Some(Gesture::JoyAxis {
            port: 1,
            axis: 2,
            polarity: -1,
        });
        state.configured[2] = Some(Gesture::JoyHat {
            port: 0,
            hat: 1,
            dir: 8,
        });
    }
    for (control, alternate, expected) in [
        (0, 0, "[J2 B4]"),
        (0, 1, "[J1 A2 -]"),
        (1, 0, "[J0 H1 8]"),
        (1, 1, ""),
    ] {
        assert_eq!(
            control_name(&driver.controls, 0, control, alternate),
            expected
        );
    }
}

struct TestPad(crate::host::JoystickInfo);
impl crate::host::JoystickDevice for TestPad {
    fn info(&self) -> &crate::host::JoystickInfo {
        &self.0
    }
}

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
    process_input_event(&input, &key_event(true, sdl2_keys::SDLK_UP, false, false));
    assert_eq!(input.immediate().key[0][0] & 0xff, 1);
}

#[test]
fn sessions_keep_bindings_text_and_repeat_edges_independent() {
    let first = Driver::new();
    let second = Driver::new();
    first.bind_menu(32, 0);
    second.bind_menu(97, 0);
    first.controls.enter_character_mode();
    process_input_event(&first.controls, &text("é"));
    process_input_event(&second.controls, &key_event(true, 97, false, false));
    assert_eq!(first.controls.next_character(), u32::from('é'));
    assert_eq!(second.controls.next_character(), 0);
    assert_eq!(first.menu(0), 0);
    assert_eq!(second.menu(0) & 0xff, 1);
    first
        .controls
        .configure_repeat(1, 2, 1, false, u32::MAX - 2);
    let keys = second.controls.immediate();
    second.controls.advance(keys, keys, u32::MAX - 2);
    assert_eq!(second.controls.pulsed().menu[0], 1);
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
    process_input_event(&input, &key_event(true, 32, false, false));
    process_input_event(
        &input,
        &HostEvent::JoyButton {
            port: 45,
            button: 0,
            down: true,
        },
    );
    assert_eq!(input.immediate().key[0][0] & 0xff, 2);
    process_input_event(&input, &HostEvent::JoyRemoved { instance: 45 });
    assert_eq!(input.immediate().key[0][0] & 0xff, 1);
    process_input_event(&input, &key_event(false, 32, false, false));
    input.begin_input_frame();
    assert_eq!(input.immediate().key[0][0], 0);
    process_input_event(
        &input,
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
        &HostEvent::JoyButton {
            port: 45,
            button: 0,
            down: true,
        },
    );
    assert_eq!(input.immediate().key[0][0], 1);
}
