//! Rust communication facade for state, playback and dialogue orchestration.

use crate::comm::Comm;
use std::ffi::{c_int, c_uint};
use uqm_engine::observe::CheckpointView;
use uqm_engine::StoryKey;

use super::segue::Segue;

mod response_commands;
pub(crate) use response_commands::observe_responses;
mod speech;
#[cfg(test)]
pub use response_commands::do_response_phrase;
pub use response_commands::rust_clear_responses;

// ============================================================================
// Response System
// ============================================================================

/// Resolve a phrase name against the offered list on the game thread.
pub fn response_choices(comm: &Comm) -> uqm_engine::observe::ResponseChoices {
    comm.responses().choices(|reference| {
        let table = comm.display.phrases.as_ref()?;
        if reference == 0 || reference as usize > table.len() {
            return None;
        }
        table
            .phrase(reference - 1)?
            .name
            .map(|name| name.to_string_lossy().into_owned())
    })
}

/// Execute selected response callback — passes response_ref as argument (RS-REQ-011).
#[cfg(test)]
pub fn rust_execute_response(comm: &mut Comm, cx: &mut uqm_engine::battle::Cx<'_>) -> u16 {
    let Some(response) = comm.responses().get_selected() else {
        return 0;
    };
    let reference = response.reference();
    if let Some(choice) = response.selection() {
        choice.dispatch(
            comm,
            cx,
            &mut uqm_engine::observe::Io {
                observer: &mut uqm_engine::observe::Unobserved,
            },
        );
    }
    reference
}

// ============================================================================
// Segue (P04)
// @plan PLAN-20260314-COMM.P04
// ============================================================================

/// Set segue state (0=Peace, 1=Hostile, 2=Victory, 3=Defeat).
pub fn rust_set_segue(comm: &mut Comm, segue: c_uint) {
    comm.set_segue(Segue::from(segue));
}

// ============================================================================
// Talk Segue & Main Loop (P09)
// @plan PLAN-20260314-COMM.P09
// ============================================================================

/// Run one iteration of the alien talk segue for the given wait-track.
///
/// Matches C `AlienTalkSegue(comm, wait_track)`.
/// Returns 1 if talking finished (reached end), 0 otherwise.
pub fn rust_alien_talk_segue(
    comm: &mut Comm,
    input: &uqm_engine::input::InputSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    wait: c_uint,
) -> c_int {
    let aborted = super::talk_segue::check_abort_external(cx.world);
    run_alien_talk_unlocked(
        comm,
        wait,
        aborted,
        &mut (cx, io),
        |comm, (cx, _)| super::talk_segue::alien_talk_first_call_init(comm, cx),
        |comm, (cx, io), wait| {
            super::talk_segue::dinput::run_talk_segue_dinput(comm, input, cx, io, wait)
        },
        |_, (cx, _)| super::talk_segue::fade_music_to_foreground_bridge(&cx.kernel.renderer),
    )
}

fn run_alien_talk_unlocked<C>(
    comm: &mut Comm,
    wait: u32,
    aborted: bool,
    context: &mut C,
    initialize: impl FnOnce(&mut Comm, &mut C),
    playback: impl FnOnce(&mut Comm, &mut C, u32) -> bool,
    fade: impl FnOnce(&mut Comm, &mut C),
) -> c_int {
    let initialize_needed = {
        let state = &mut *comm;
        if aborted || state.is_talking_finished() {
            return 0;
        }
        let needed = !state.first_talk_call;
        state.first_talk_call = true;
        needed
    };
    if initialize_needed {
        initialize(comm, context);
    }
    let finished = playback(comm, context, wait);
    comm.set_talking_finished(finished);
    if finished {
        fade(comm, context);
    }
    i32::from(finished)
}

/// One frame of the live conversation (C `DoCommunication`, comm.c:1097-1139):
/// pending speech first, then the response phase, or the last replay of the
/// alien's speech when nothing is offered. Returns 0 once the conversation
/// is over.
pub fn rust_do_communication(
    comm: &mut Comm,
    input: &uqm_engine::input::InputSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
) -> c_int {
    if speech::run_pending(comm, input, cx, io) {
        return 1;
    }
    if super::talk_segue::check_abort_external(cx.world) {
        return 0;
    }
    response_commands::observe_responses(comm, io);
    io.observer
        .checkpoint(&CheckpointView::ResponsesReady(true));
    let response_count = {
        let state = &*comm;
        state.responses().count()
    };

    if response_count == 0 {
        let fade = (super::talk_segue::c_bridge::ONE_SECOND_TICKS * 3) as i16;
        let timeout = uqm_engine::sound::heart_ffi::fade_music(&cx.kernel.renderer, 0u8, fade);
        super::talk_segue::run_last_replay_bridge(comm, cx, io, timeout as i32);
        return 0;
    }
    respond(comm, input, cx, io);
    1
}

/// The offered list as it is drawn: top line, count and highlighted entry.
fn shown_responses(comm: &Comm) -> (u8, u8, u8) {
    (
        comm.top_response.unwrap_or(0),
        comm.responses().count() as u8,
        comm.responses().selected().max(0) as u8,
    )
}

/// One frame of the response phase (C `PlayerResponseInput`, comm.c:985-1053).
fn respond(
    comm: &mut Comm,
    input: &uqm_engine::input::InputSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
) {
    use super::talk_segue::{self as segue, c_bridge};
    if comm.top_response.is_none() {
        comm.top_response = Some(0);
        let (top, count, current) = shown_responses(comm);
        c_bridge::call_refresh_responses(comm, cx, top, count, current);
    }
    if segue::check_select_external(input) {
        response_commands::deliver_selected(comm, cx, io);
        return;
    }
    if segue::check_cancel_external(input) && !segue::won_last_battle_external(cx.world) {
        io.observer
            .checkpoint(&CheckpointView::ResponsesReady(false));
        c_bridge::call_select_conversation_summary(comm, cx, io);
        return;
    }
    if segue::check_left_external(input) {
        io.observer
            .checkpoint(&CheckpointView::ResponsesReady(false));
        replay(comm, input, cx, io);
    } else {
        let up = segue::check_up_external(input);
        if up || segue::check_down_external(input) {
            let count = comm.responses().count();
            let current = comm.responses().selected().max(0) as usize;
            let next = if up {
                (current + count - 1) % count
            } else {
                (current + 1) % count
            };
            comm.responses_mut().select(next as i32);
            let (mut top, count, selected) = shown_responses(comm);
            let selected_below = super::sis_graphics::refresh_responses(
                comm,
                cx.world.activity(),
                top,
                count,
                selected,
            );
            if selected < top {
                top = 0;
                comm.top_response = Some(top);
                c_bridge::call_refresh_responses(comm, cx, top, count, selected);
            } else if selected_below {
                top = selected;
                comm.top_response = Some(top);
                c_bridge::call_refresh_responses(comm, cx, top, count, selected);
            }
        }
    }
    c_bridge::call_update_comm_graphics(comm, input, &mut cx.world.random);
    let deadline = comm.next_response_deadline;
    cx.kernel.input_runtime().sleep_until(cx, deadline);
    comm.next_response_deadline =
        c_bridge::clock::now_ticks() + (c_bridge::ONE_SECOND_TICKS as u32) / 40;
}

/// Replay the alien's last speech under what the player said (C
/// `SelectReplay (pES)`, comm.c:975-983), then restore the offered list.
fn replay(
    comm: &mut Comm,
    input: &uqm_engine::input::InputSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
) {
    use super::talk_segue::{self as segue, c_bridge};
    segue::fade_music_to_background_bridge(&cx.kernel.renderer);
    c_bridge::call_feedback_player_phrase(comm, cx);
    let _ = segue::dinput::run_talk_segue_dinput(comm, input, cx, io, 0);
    if !segue::check_abort_external(cx.world) {
        let (top, count, current) = shown_responses(comm);
        c_bridge::call_refresh_responses(comm, cx, top, count, current);
        segue::fade_music_to_foreground_bridge(&cx.kernel.renderer);
    }
}

// ============================================================================
// Speech Graphics (P10)
// @plan PLAN-20260314-COMM.P10
// ============================================================================

/// Initialize speech graphics (oscilloscope + slider) for this encounter.
///
/// Matches C `InitSpeechGraphics`.
pub fn rust_init_speech_graphics(comm: &mut Comm) {
    crate::comm::speech_graphics::SpeechGraphics::init(comm);
}

/// Rate-limited update of speech graphics display.
///
/// Matches C `UpdateSpeechGraphics`. Uses current system time for rate
/// limiting. In test mode, operates on state fields only.
pub fn rust_update_speech_graphics(comm: &mut Comm) {
    let now_ms = uqm_engine::host::unix_millis()
        .map(super::speech_graphics::update_timestamp)
        .unwrap_or(0);
    crate::comm::speech_graphics::SpeechGraphics::update(comm, now_ms);
}

// ============================================================================
// NPC Phrase (P04)
// @plan PLAN-20260326-COMMPT2.P04
// @requirement REQ-NP-001, REQ-NP-002, REQ-NP-003, REQ-NP-004
// ============================================================================

const ALLIANCE_NAME_BUF_SIZE: usize = 400;

fn format_alliance_name(buffer: &mut [u8], phrase: &[u8], commander: Option<&[u8]>) {
    let mut used = phrase.len().min(buffer.len() - 1);
    buffer[..used].copy_from_slice(&phrase[..used]);
    if let Some(name) = commander {
        let end = name
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(name.len());
        let count = end.min(buffer.len() - used - 1);
        buffer[used..used + count].copy_from_slice(&name[..count]);
        used += count;
    }
    buffer[used] = 0;
}

pub(crate) fn admitted_name(comm: &Comm, name: super::races::script::Name) -> &[u8] {
    use super::races::script::Name;
    let resources = comm.conversation_resources();
    match name {
        Name::Commander => resources.commander_name.as_bytes(),
        Name::Ship => resources.ship_name.as_bytes(),
    }
}

pub fn npc_phrase(
    comm: &mut Comm,
    fragment: super::races::script::TextFragment,
    callback: super::glue::PhraseCallback,
) {
    use super::races::script::TextFragment;
    let callback = comm.queue_phrase_callback(callback);
    match fragment {
        TextFragment::Name(name) => {
            uqm_engine::sound::heart_ffi::splice_track(
                comm.phrase_files.as_ref(),
                None,
                Some(admitted_name(comm, name)),
                None,
                callback,
            );
        }
        TextFragment::Phrase(id) => {
            let Some(phrase) = comm
                .display
                .phrases
                .as_ref()
                .and_then(|table| table.phrase(id.table_index()))
            else {
                return;
            };
            let Some(text) = phrase.text else { return };
            uqm_engine::sound::heart_ffi::splice_track(
                comm.phrase_files.as_ref(),
                phrase.clip,
                Some(text),
                phrase.timestamp,
                callback,
            );
        }
    }
}

/// Speak the alliance variant beginning at `first`, without treating a negative ID as text.
pub fn npc_alliance_name(
    world: &uqm_engine::World,
    comm: &mut Comm,
    first: super::races::script::PhraseId,
    callback: super::glue::PhraseCallback,
) {
    let callback = comm.queue_phrase_callback(callback);
    let variant = world.story_state(StoryKey::NEW_ALLIANCE_NAME) as u16;
    let Some(phrase) = comm
        .display
        .phrases
        .as_ref()
        .and_then(|table| table.phrase(first.table_index().checked_add(variant)?))
        .and_then(|phrase| phrase.text)
    else {
        return;
    };
    let mut buffer = [0; ALLIANCE_NAME_BUF_SIZE];
    format_alliance_name(
        &mut buffer,
        phrase,
        (variant == 3).then_some(world.data.flagship.commander_name.as_slice()),
    );
    let end = buffer
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(buffer.len());
    let text = &buffer[..end];
    uqm_engine::sound::heart_ffi::splice_track(
        comm.phrase_files.as_ref(),
        None,
        Some(text),
        None,
        callback,
    );
}

pub(crate) fn splice_phrase(comm: &mut Comm, id: super::races::script::PhraseId) {
    let Some(phrase) = comm
        .display
        .phrases
        .as_ref()
        .and_then(|table| table.phrase(id.table_index()))
    else {
        return;
    };
    let Some(text) = phrase.text else { return };
    if let Some(clip) = phrase.clip {
        uqm_engine::sound::heart_ffi::splice_multi_track(
            comm.phrase_files.as_ref(),
            &[clip],
            Some(text),
        );
    } else {
        uqm_engine::sound::heart_ffi::splice_track(
            comm.phrase_files.as_ref(),
            None,
            Some(text),
            None,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::ffi::CString;

    #[test]
    fn alliance_name_truncates_and_terminates_each_buffer_size() {
        for size in 1..12 {
            let mut buffer = vec![255; size];
            format_alliance_name(&mut buffer, b"Alliance ", Some(b"Zelnik\0ignored"));
            let expected = b"Alliance Zelnik";
            let length = expected.len().min(size - 1);
            assert_eq!(&buffer[..length], &expected[..length]);
            assert_eq!(buffer[length], 0);
        }
        let mut buffer = [255; 32];
        format_alliance_name(&mut buffer, b"Alliance", None);
        assert_eq!(&buffer[..9], b"Alliance\0");
    }

    fn reset_state(comm: &mut Comm) {
        comm.uninit();
    }

    #[test]
    #[serial]
    fn test_ffi_init_uninit() {
        let mut owner = Comm::new();
        let comm = &mut owner;
        reset_state(comm);

        assert!(comm.init().is_ok());
        assert!(comm.is_initialized());

        comm.uninit();
        assert!(!comm.is_initialized());
    }

    #[test]
    #[serial]
    fn test_ffi_response_system() {
        let mut owner = Comm::new();
        let comm = &mut owner;
        reset_state(comm);
        assert!(comm.init().is_ok());

        let text1 = CString::new("Option A").unwrap();
        let text2 = CString::new("Option B").unwrap();

        assert_eq!(do_response_phrase(comm, 1, Some(text1.as_c_str()), None), 1);
        assert_eq!(do_response_phrase(comm, 2, Some(text2.as_c_str()), None), 1);

        assert_eq!(comm.responses().count() as c_int, 2);

        comm.display_responses();
        assert_eq!(comm.selected_response(), 0);

        comm.select_next_response();
        assert_eq!(comm.selected_response(), 1);

        rust_clear_responses(comm);
        assert_eq!(comm.responses().count() as c_int, 0);

        comm.uninit();
    }

    #[test]
    #[serial]
    fn test_ffi_state_queries() {
        let mut owner = Comm::new();
        let comm = &mut owner;
        reset_state(comm);
        assert!(comm.init().is_ok());

        assert!(!comm.is_talking_finished());
        comm.set_talking_finished(1 != 0);
        assert!(comm.is_talking_finished());

        comm.set_intro_mode(super::super::CommIntroMode::from(2));
        assert_eq!(comm.intro_mode() as u32, 2);

        comm.set_fade_time(30);
        assert_eq!(comm.fade_time(), 30);

        assert!(!comm.is_input_paused());
        comm.set_input_paused(1 != 0);
        assert!(comm.is_input_paused());

        comm.uninit();
    }

    #[test]
    #[serial]
    fn test_ffi_null_safety() {
        let mut owner = Comm::new();
        let comm = &mut owner;
        reset_state(comm);
        assert!(comm.init().is_ok());

        assert_eq!(do_response_phrase(comm, 1, None, None), 0);

        comm.uninit();
    }

    /// The Rust-ported `VisitStarBase` sets the intro mode for the Commander
    /// conversation that follows its time passage. That mode must be the one
    /// the talk segue reads, and it must survive the hail's state reset.
    #[test]
    #[serial]
    fn supplied_intro_transition_survives_the_encounter_reset() {
        let mut owner = Comm::new();
        let comm = &mut owner;
        reset_state(comm);
        assert!(comm.init().is_ok());

        comm.set_intro_transition(super::super::CommIntroMode::from(3), 1680);
        assert_eq!(comm.intro_mode() as u32, 3);
        assert_eq!(comm.fade_time(), 1680);

        comm.reset_for_encounter();
        assert_eq!(comm.intro_mode() as u32, 3);
        assert_eq!(comm.fade_time(), 1680);

        comm.uninit();
    }
}

#[cfg(test)]
#[test]
#[serial_test::serial]
fn alien_talk_callbacks_mutate_the_supplied_session_in_order() {
    let comm = &mut Comm::new();
    let mut calls = Vec::new();
    let finished = run_alien_talk_unlocked(
        comm,
        1,
        false,
        &mut calls,
        |comm, calls| {
            comm.disable_phrase(7);
            calls.push("initialize");
        },
        |comm, calls, wait| {
            assert_eq!(wait, 1);
            assert!(!comm.phrase_enabled(7));
            calls.push("playback");
            true
        },
        |comm, calls| {
            assert!(comm.is_talking_finished());
            calls.push("fade");
        },
    );
    assert_eq!(finished, 1);
    assert!(comm.is_talking_finished());
    assert_eq!(calls, ["initialize", "playback", "fade"]);
}
