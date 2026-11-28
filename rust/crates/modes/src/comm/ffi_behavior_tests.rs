//! The communication session driven the way the conversation code drives it:
//! responses offered and chosen, settings, phrase state, segues and the
//! encounter lifecycle.

use std::ffi::{c_int, c_uint, CStr, CString};
use std::sync::atomic::{AtomicU16, Ordering};

use serial_test::serial;

use super::ffi::*;

use super::Comm;

fn offer(
    comm: &mut Comm,
    text: &str,
    reference: u16,
    func: Option<crate::comm::response::ResponseFunc>,
) -> c_int {
    let text = CString::new(text).unwrap();
    do_response_phrase(comm, reference, Some(text.as_c_str()), func)
}

static CHOSEN: AtomicU16 = AtomicU16::new(0);

fn remember_choice(_comm: &mut Comm, _cx: &mut uqm_engine::battle::Cx<'_>, reference: u16) {
    CHOSEN.store(reference, Ordering::SeqCst);
}

#[test]
#[serial]
fn the_system_is_initialised_cleared_and_uninitialised() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    comm.uninit();
    assert!(!comm.is_initialized());
    assert!(comm.init().is_ok());
    assert!(comm.is_initialized());
    offer(comm, "kept?", 1, None);
    comm.clear();
    assert_eq!(
        comm.responses().count() as c_int,
        0,
        "clearing drops the conversation"
    );
    comm.uninit();
    assert!(!comm.is_initialized());
}

#[test]
#[serial]
fn responses_are_offered_displayed_and_selected_with_wraparound() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());
    assert_eq!(offer(comm, "Who are you?", 10, None), 1);
    assert_eq!(offer(comm, "Goodbye.", 20, None), 1);
    assert_eq!(offer(comm, "Give me your ship.", 30, None), 1);

    assert_eq!(comm.responses().count() as c_int, 3);
    comm.display_responses();
    assert_eq!(comm.selected_response(), 0);

    assert!(comm.select_next_response());
    assert_eq!(comm.selected_response(), 1);
    assert!(comm.select_next_response());
    assert!(comm.select_next_response());
    assert_eq!(comm.selected_response(), 0, "next wraps to the first");
    assert!(comm.select_prev_response());
    assert_eq!(comm.selected_response(), 2, "previous wraps to the last");

    assert!(comm.responses_mut().select(1));
    assert_eq!(comm.selected_response(), 1);
    assert!(!comm.responses_mut().select(3));
    assert!(!comm.responses_mut().select(-1));
    assert_eq!(comm.selected_response(), 1, "a bad index changes nothing");
}

#[test]
#[serial]
fn there_is_nothing_to_select_without_responses() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());

    assert!(!comm.select_next_response());
    assert!(!comm.select_prev_response());
    assert!(!comm.responses_mut().select(0));
    assert_eq!(
        crate::comm::with_test_context(|cx| rust_execute_response(comm, cx)),
        0
    );
}

#[test]
#[serial]
fn a_response_with_a_handler_calls_it_with_its_reference() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());
    CHOSEN.store(0, Ordering::SeqCst);
    offer(comm, "First", 11, None);
    offer(comm, "Second", 22, Some(remember_choice));

    assert!(comm.responses_mut().select(1));
    assert_eq!(
        crate::comm::with_test_context(|cx| rust_execute_response(comm, cx)),
        22
    );

    assert_eq!(CHOSEN.load(Ordering::SeqCst), 22);
}

#[test]
#[serial]
fn a_response_without_a_handler_just_reports_its_reference() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());
    CHOSEN.store(0, Ordering::SeqCst);
    offer(comm, "Plain", 33, None);

    comm.display_responses();
    assert_eq!(
        crate::comm::with_test_context(|cx| rust_execute_response(comm, cx)),
        33
    );

    assert_eq!(CHOSEN.load(Ordering::SeqCst), 0);
}

#[test]
#[serial]
fn offering_a_response_needs_readable_text() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());
    let bad = [0xffu8, 0xfe, 0];

    assert_eq!(do_response_phrase(comm, 1, None, None), 0);
    assert_eq!(
        do_response_phrase(
            comm,
            1,
            Some(CStr::from_bytes_with_nul(&bad).unwrap()),
            None
        ),
        0
    );
    assert_eq!(comm.responses().count() as c_int, 0);
}

#[test]
#[serial]
fn response_text_is_borrowed_without_a_caller_buffer() {
    let mut comm = Comm::new();
    assert!(comm.init().is_ok());
    offer(&mut comm, "Tell me about your homeworld.", 5, None);
    assert_eq!(
        comm.responses().get(0).unwrap().response_text,
        "Tell me about your homeworld."
    );
    assert!(comm.responses().get(1).is_none());
    assert!(comm.responses().get(usize::MAX).is_none());
}

#[test]
#[serial]
fn clearing_responses_empties_the_list() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());
    offer(comm, "a", 1, None);
    offer(comm, "b", 2, None);

    rust_clear_responses(comm);
    assert_eq!(comm.responses().count() as c_int, 0);
    assert_eq!(
        crate::comm::with_test_context(|cx| rust_execute_response(comm, cx)),
        0
    );
}

#[test]
#[serial]
fn the_encounter_lifecycle_begins_and_ends_in_order() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());

    if crate::comm::encounter::is_encounter_active(comm) as c_int == 1 {
        assert!(crate::comm::encounter::end_encounter_abort(comm).is_ok());
    }
    assert_eq!(
        crate::comm::encounter::is_encounter_active(comm) as c_int,
        0
    );
    assert!(
        !crate::comm::encounter::end_encounter_normal(comm).is_ok(),
        "nothing to end"
    );
    assert!(crate::comm::encounter::end_encounter_abort(comm).is_err());

    assert!(crate::comm::encounter::begin_encounter(comm).is_ok());
    assert_eq!(
        crate::comm::encounter::is_encounter_active(comm) as c_int,
        1
    );
    assert!(
        !crate::comm::encounter::begin_encounter(comm).is_ok(),
        "one encounter at a time"
    );
    assert!(crate::comm::encounter::end_encounter_normal(comm).is_ok());
    assert_eq!(
        crate::comm::encounter::is_encounter_active(comm) as c_int,
        0
    );

    assert!(crate::comm::encounter::begin_encounter(comm).is_ok());
    assert!(crate::comm::encounter::end_encounter_abort(comm).is_ok());
    assert_eq!(
        crate::comm::encounter::is_encounter_active(comm) as c_int,
        0
    );

    assert!(
        crate::comm::encounter::end_encounter_attack(comm).is_ok(),
        "attacking without hailing still ends cleanly"
    );
    assert_eq!(
        crate::comm::encounter::is_encounter_active(comm) as c_int,
        0
    );
}

#[test]
#[serial]
fn talking_state_intro_mode_fade_and_input_pause_are_plain_settings() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());

    assert!(!comm.is_talking_finished());
    comm.set_talking_finished(1 != 0);
    assert!(comm.is_talking_finished());
    comm.set_talking_finished(0 != 0);
    assert!(!comm.is_talking_finished());

    for mode in 0..4 {
        comm.set_intro_mode(super::CommIntroMode::from(mode));
        assert_eq!(comm.intro_mode() as u32, mode);
    }
    comm.set_intro_mode(super::CommIntroMode::from(77));
    assert_eq!(
        comm.intro_mode() as u32,
        0,
        "unknown modes fall back to the default"
    );

    comm.set_fade_time(250);
    assert_eq!(comm.fade_time(), 250);

    assert!(!comm.is_input_paused());
    comm.set_input_paused(1 != 0);
    assert!(comm.is_input_paused());
    comm.set_input_paused(0 != 0);
    assert!(!comm.is_input_paused());
}

#[test]
#[serial]
fn phrases_can_be_disabled_once_and_stay_disabled() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());

    assert_eq!(i32::from(comm.phrase_enabled(5)), 1);
    comm.disable_phrase(5);
    assert_eq!(i32::from(comm.phrase_enabled(5)), 0);
    assert_eq!(
        i32::from(comm.phrase_enabled(6)),
        1,
        "other phrases are unaffected"
    );
}

#[test]
#[serial]
fn the_segue_round_trips_and_maps_to_a_battle_outcome() {
    let mut owner = Comm::new();
    let comm = &mut owner;
    assert!(comm.init().is_ok());

    for (segue, battle) in [(0, 0), (1, 1), (2, 1), (3, 1)] {
        rust_set_segue(comm, segue);
        assert_eq!(u32::from(comm.get_segue()), segue);
        assert_eq!(comm.get_segue().to_battle_segue(), battle, "segue {segue}");
    }
    rust_set_segue(comm, 99);
    assert_eq!(u32::from(comm.get_segue()), 0, "unknown segues mean peace");
}

#[test]
#[serial]
fn the_speech_graphics_and_response_list_refresh_on_the_real_renderer() {
    super::sis_graphics_font_tests::with_display(
        concat!(
            module_path!(),
            "::the_speech_graphics_and_response_list_refresh_on_the_real_renderer"
        ),
        |comm, _, _content| {
            rust_init_speech_graphics(comm);
            rust_update_speech_graphics(comm);
            offer(comm, "Choice", 1, None);
            super::sis_graphics::refresh_responses(comm, 0, 0, 1, 0);
            assert_eq!(
                comm.responses().count() as c_int,
                1,
                "refreshing the list leaves the responses alone"
            );
        },
    );
}

#[test]
fn state_accessors_use_safe_rust_signatures() {
    let _: fn(&mut Comm, &mut uqm_engine::battle::Cx<'_>) -> u16 = rust_execute_response;
    let _: fn(&mut Comm) = rust_init_speech_graphics;
    let _: fn(&mut Comm) = rust_update_speech_graphics;

    let _: fn(&mut Comm) = rust_clear_responses;
    let _: fn(&Comm) -> super::CommIntroMode = Comm::intro_mode;
    let _: fn(&mut Comm, super::CommIntroMode) = Comm::set_intro_mode;
    let _: fn(&Comm) -> u32 = Comm::fade_time;
    let _: fn(&mut Comm, u32) = Comm::set_fade_time;
    let _: fn(&Comm, i32) -> bool = Comm::phrase_enabled;
    let _: fn(&mut Comm, i32) = Comm::disable_phrase;
    let _: fn(&mut Comm, segue: c_uint) = rust_set_segue;
}
