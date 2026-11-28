//! Talk segue and dialogue frame helpers.
//!
//! Implements the playback and response-selection pieces of the live
//! conversation loop driven by `ffi::rust_do_communication`. Matches C
//! `DoTalkSegue`, `TalkSegue`, `AlienTalkSegue`, `SelectResponse` and
//! `DoLastReplay` from `sc2/src/uqm/comm.c` lines 565–1095.
//!
//! @plan PLAN-20260314-COMM.P09

mod intro;
use intro::comm_intro_transition;
#[cfg(test)]
use intro::sis_space_rect;

use super::response::ResponseFunc;
use super::state::Comm;
use c_bridge::music_volume::{BACKGROUND, FOREGROUND};
use std::ffi::c_int;
use uqm_engine::input::InputSession;
use uqm_engine::observe::CheckpointView;
use uqm_engine::{battle::Cx, math::RandomContext as Stream, observe::Io, World};

fn communication_background_volume(background: u8, using_speech: u32) -> u8 {
    if using_speech != 0 {
        background / 2
    } else {
        background
    }
}

// ============================================================================
// Wait-track sentinel
// ============================================================================

/// Pass to the talk segue to mean "wait for all tracks".
/// Matches C `WAIT_TRACK_ALL` which is set to the maximum COUNT value.
pub const WAIT_TRACK_ALL: u32 = u32::MAX;

mod fresh_press;

/// Engine playback, subtitle and drawing calls the dialogue loop shares.
pub(super) mod c_bridge {
    use super::{Comm, InputSession, Stream};
    pub use crate::comm::comm_abi::check_subtitles;
    pub use crate::comm::comm_abi::clear_subtitles;
    pub use crate::comm::comm_abi::clear_subtitles_pending;
    pub use crate::comm::comm_abi::comm_redraw_subtitles;
    pub use crate::comm::comm_abi::reset_clear_subtitles;
    pub use crate::comm::commanim_abi::runtime::draw_alien_frame;
    pub use crate::comm::commanim_abi::runtime::init_comm_animations;
    pub use crate::comm::commanim_abi::runtime::process_comm_animations;
    use std::ffi::c_int;
    pub use uqm_engine::host as clock;
    pub use uqm_engine::sound::heart_ffi::fade_music as FadeMusic;
    pub use uqm_engine::sound::heart_ffi::fast_forward_page as FastForward_Page;
    pub use uqm_engine::sound::heart_ffi::fast_forward_smooth as FastForward_Smooth;
    pub use uqm_engine::sound::heart_ffi::fast_reverse_page as FastReverse_Page;
    pub use uqm_engine::sound::heart_ffi::fast_reverse_smooth as FastReverse_Smooth;
    pub use uqm_engine::sound::heart_ffi::jump_track as JumpTrack;
    pub use uqm_engine::sound::heart_ffi::play_track as PlayTrack;
    pub use uqm_engine::sound::heart_ffi::playing_track as PlayingTrack;
    use uqm_engine::sound::music::{remember_music, MusicRequest};

    pub fn pulsed_menu_key(input: &super::InputSession, key_index: c_int) -> c_int {
        input.pulsed().menu[key_index as usize]
    }

    pub fn current_menu_key(input: &super::InputSession, key_index: c_int) -> c_int {
        input.current().menu[key_index as usize]
    }

    pub mod music_volume {
        pub const BACKGROUND: i32 = 64; // BACKGROUND_VOL
        pub const FOREGROUND: i32 = 255; // FOREGROUND_VOL
    }

    /// ONE_SECOND = 840 ticks (from timelib.h)
    pub const ONE_SECOND_TICKS: i32 = 840;

    pub fn call_refresh_responses(
        comm: &mut Comm,
        cx: &mut super::Cx<'_>,
        top: u8,
        count: u8,
        cur: u8,
    ) {
        let activity = cx.world.activity();
        super::super::sis_graphics::refresh_responses(comm, activity, top, count, cur);
    }
    pub fn call_select_conversation_summary(
        comm: &mut Comm,
        cx: &mut super::Cx<'_>,
        io: &mut super::Io<'_>,
    ) {
        super::super::sis_graphics::select_conversation_summary(comm, cx, io);
    }
    pub fn call_update_comm_graphics(comm: &mut Comm, input: &InputSession, rng: &mut Stream) {
        super::do_update_animations(comm, input, false, rng)
    }
    /// Show what the player last said above a replay (C `SelectReplay`,
    /// comm.c:975-983, feeding back `phrase_buf`).
    pub fn call_feedback_player_phrase(comm: &mut Comm, cx: &mut super::Cx<'_>) {
        let activity = cx.world.activity();
        super::super::sis_graphics::feedback_player_phrase(
            comm,
            activity,
            Some(comm.player_statement.as_bytes()),
        );
    }

    /// Play alien music from CommData.AlienSong (port of c_PlayAlienMusic).
    pub fn play_alien_music(comm: &mut Comm, enabled: bool) {
        if let Some(song) = &comm.assets().song {
            remember_music(MusicRequest::Track(song.playback()), true, 1, enabled);
        }
    }

    pub fn set_color_map_from_comm_data(comm: &mut Comm) {
        if let Some(palette) = &comm.assets().palette {
            palette.apply(&comm.presentation.renderer);
        }
    }
}

pub mod dinput {
    use super::fresh_press::FreshPressLatch;
    use super::Comm;
    use super::{
        c_bridge, c_int, CheckpointView, InputSession, KEY_MENU_CANCEL, KEY_MENU_LEFT,
        KEY_MENU_RIGHT,
    };
    use uqm_engine::{battle::Cx, observe::Io};

    const MENU_SOUND_NONE: u16 = 0;
    const OPT_PC: c_int = 0x02;
    const CHECK_ABORT: u32 = 0x4000;

    use crate::comm::ffi::rust_update_speech_graphics;

    // DoInput-compatible talking comm struct (matches C C_TALKING_STATE)
    struct TalkingStateDInput {
        next_time: u32,
        wait_track: u16,
        rewind: c_int,
        seeking: c_int,
        ended: c_int,
    }

    // DoInput-compatible last-replay comm struct
    struct LastReplayStateDInput {
        next_time: u32,
        time_out: u32,
        cancel: FreshPressLatch,
        left: FreshPressLatch,
    }

    /// One `DoTalkSegue` frame up to its pacing sleep. `None` ends the loop
    /// without sleeping; otherwise the caller sleeps until `ts.next_time`
    /// and continues while the value is non-zero.
    fn do_talk_segue_frame(
        comm: &mut Comm,
        input: &InputSession,
        ts: &mut TalkingStateDInput,
        cx: &mut Cx<'_>,
    ) -> Option<c_int> {
        // Abort check: GLOBAL(CurrentActivity) & CHECK_ABORT
        let activity = u32::from(cx.world.activity());
        if (activity & CHECK_ABORT) != 0 {
            ts.ended = 1;
            return None;
        }

        // Cancel: skip to end
        if c_bridge::pulsed_menu_key(input, KEY_MENU_CANCEL) != 0 {
            c_bridge::JumpTrack();
            ts.ended = 1;
            return None;
        }

        // Seek input
        let (left, right) = if input.preferences().smooth_scroll == OPT_PC {
            (
                c_bridge::pulsed_menu_key(input, KEY_MENU_LEFT) != 0,
                c_bridge::pulsed_menu_key(input, KEY_MENU_RIGHT) != 0,
            )
        } else {
            (
                c_bridge::current_menu_key(input, KEY_MENU_LEFT) != 0,
                c_bridge::current_menu_key(input, KEY_MENU_RIGHT) != 0,
            )
        };

        if right {
            super::set_slider_image_frame(comm, 3);
            if input.preferences().smooth_scroll == OPT_PC {
                c_bridge::FastForward_Page();
            } else {
                c_bridge::FastForward_Smooth();
            }
            ts.seeking = 1;
        } else if left || ts.rewind != 0 {
            ts.rewind = 0;
            super::set_slider_image_frame(comm, 4);
            if input.preferences().smooth_scroll == OPT_PC {
                c_bridge::FastReverse_Page();
            } else {
                c_bridge::FastReverse_Smooth();
            }
            ts.seeking = 1;
        } else if ts.seeking != 0 {
            ts.seeking = 0;
            super::set_slider_image_frame(comm, 2);
        } else {
            c_bridge::check_subtitles(comm);
        }

        super::do_update_animations(comm, input, ts.seeking != 0, &mut cx.world.random);
        rust_update_speech_graphics(comm);

        let cur_track = c_bridge::PlayingTrack();
        ts.ended = (ts.seeking == 0 && cur_track == 0) as c_int;

        Some((ts.seeking != 0 || (cur_track != 0 && cur_track <= ts.wait_track)) as c_int)
    }

    /// Ported from c_RunTalkSegue — runs the talk segue via DoInput.
    /// Returns true if playback reached its natural end.
    pub fn run_talk_segue_dinput(
        comm: &mut Comm,
        input: &InputSession,
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        wait_track: u32,
    ) -> bool {
        // Transition animation to talking comm
        if super::want_talking_anim(comm) && super::have_talking_anim(comm) {
            if super::has_transition_anim(comm) {
                super::set_run_intro_anim(comm);
            }
            super::set_run_talking_anim(comm);
            while super::running_intro_anim(comm) {
                super::do_run_comm_anim_frame(comm, input, &mut cx.world.random);
            }
        };
        let mut ts = TalkingStateDInput {
            next_time: 0,
            wait_track: if wait_track == 0 {
                u16::MAX
            } else {
                wait_track as u16
            },
            rewind: if wait_track == 0 { 1 } else { 0 },
            seeking: 0,
            ended: 0,
        };

        if wait_track == 0 {
            io.observer
                .checkpoint(&CheckpointView::CommunicationReplay(true));
        } else if c_bridge::PlayingTrack() == 0 {
            c_bridge::PlayTrack();
        };
        cx.kernel
            .input_controls()
            .set_menu_sounds(MENU_SOUND_NONE, MENU_SOUND_NONE);
        let runtime = cx.kernel.input_runtime();
        comm.run_input(cx, io, false, |comm, cx, _| {
            let Some(more) = do_talk_segue_frame(comm, input, &mut ts, cx) else {
                return false;
            };
            runtime.sleep_until(cx, ts.next_time);
            ts.next_time = c_bridge::clock::now_ticks() + (c_bridge::ONE_SECOND_TICKS as u32) / 60;
            more != 0
        });
        {
            if wait_track == 0 {
                io.observer
                    .checkpoint(&CheckpointView::CommunicationReplay(false));
            }
            c_bridge::clear_subtitles(comm);

            if ts.ended != 0 {
                super::set_slider_image_frame(comm, 8);
            }

            // Transition back to silent
            if super::running_talking_anim(comm) {
                super::set_stop_talking_anim(comm);
            }
            while super::running_talking_anim(comm) {
                super::do_run_comm_anim_frame(comm, input, &mut cx.world.random);
            }
        };
        ts.ended != 0
    }

    // DoInput callback for last replay (replaces c_DoLastReplay)
    fn do_last_replay_frame(
        comm: &mut Comm,
        input: &InputSession,
        lrs: &mut LastReplayStateDInput,
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
    ) -> c_int {
        let activity = cx.world.activity() as u32;
        if (activity & CHECK_ABORT) != 0 {
            return 0;
        }

        if c_bridge::clock::now_ticks() > lrs.time_out {
            return 0;
        }

        let won_last_battle = (activity & 0xFF) == 5; // WON_LAST_BATTLE

        // Both latches advance every callback so neither goes stale while the
        // other acts.
        let cancel_pressed = lrs.cancel.pressed(input, KEY_MENU_CANCEL);
        let left_pressed = lrs.left.pressed(input, KEY_MENU_LEFT);

        let summary = cancel_pressed && !won_last_battle;
        if summary || left_pressed {
            // The summary and the replay both lower the music first and fade
            // it out afterwards.
            let renderer = cx.kernel.renderer.clone();
            let volume = super::communication_background_volume(
                uqm_engine::sound::types::NORMAL_VOLUME as u8,
                cx.kernel.using_speech,
            );
            c_bridge::FadeMusic(&renderer, volume, c_bridge::ONE_SECOND_TICKS as i16);
            if summary {
                super::super::sis_graphics::select_conversation_summary(comm, cx, io);
            } else {
                run_talk_segue_dinput(comm, input, cx, io, 0);
            }
            lrs.time_out =
                c_bridge::FadeMusic(&renderer, 0, (c_bridge::ONE_SECOND_TICKS * 2) as i16)
                    + (c_bridge::ONE_SECOND_TICKS as u32) / 60;
        }

        super::do_update_animations(comm, input, false, &mut cx.world.random);

        cx.kernel.input_runtime().sleep_until(cx, lrs.next_time);
        lrs.next_time = c_bridge::clock::now_ticks() + (c_bridge::ONE_SECOND_TICKS as u32) / 40;

        1
    }

    /// Ported from c_RunLastReplay — runs the last replay via DoInput.
    pub fn run_last_replay_dinput(comm: &mut Comm, cx: &mut Cx<'_>, io: &mut Io<'_>, timeout: i32) {
        let runtime = cx.kernel.input_runtime();
        let input = runtime.input();
        let mut lrs = LastReplayStateDInput {
            next_time: 0,
            time_out: timeout as u32 + (c_bridge::ONE_SECOND_TICKS as u32) / 60,
            cancel: FreshPressLatch::entering(input, KEY_MENU_CANCEL),
            left: FreshPressLatch::entering(input, KEY_MENU_LEFT),
        };
        comm.run_input(cx, io, false, |comm, cx, io| {
            do_last_replay_frame(comm, input, &mut lrs, cx, io) != 0
        });
    }
}

// Menu key indices — matches the second enum in sc2/src/uqm/controls.h
// (KEY_PAUSE=0..KEY_FULLSCREEN=4 precede these)
// @plan PLAN-20260326-COMMPT2.P03

const KEY_MENU_UP: c_int = 5;
const KEY_MENU_DOWN: c_int = 6;
const KEY_MENU_LEFT: c_int = 7;
const KEY_MENU_RIGHT: c_int = 8;
const KEY_MENU_SELECT: c_int = 9;
const KEY_MENU_CANCEL: c_int = 10;

// ============================================================================
// select_response — handle player selecting a response
// ============================================================================

/// Process the player selecting a response (C `SelectResponse`, comm.c:938-956).
///
/// Keeps the chosen text as the player's statement for replay and the
/// summary, shows it, stops the alien track and clears the offered list.
/// Returns the callback and its reference for the caller to run, or `None`
/// when the highlighted response has no callback.
pub fn select_response(activity: u16, comm: &mut Comm) -> Option<(ResponseFunc, u16)> {
    let (func, response_ref, statement) = {
        let response = comm.responses().get_selected()?;
        (
            response.response_func?,
            response.response_ref,
            super::sis_graphics::response_page_text(&response.response_text),
        )
    };
    comm.player_statement = std::ffi::CString::from_vec_lossy(statement);
    super::sis_graphics::feedback_player_phrase(
        comm,
        activity,
        Some(comm.player_statement.as_bytes()),
    );
    uqm_engine::sound::heart_ffi::stop_track();
    c_bridge::clear_subtitles(comm);
    set_slider_image_frame(comm, 2);
    c_bridge::FadeMusic(
        c_bridge::music_volume::BACKGROUND as u8,
        c_bridge::ONE_SECOND_TICKS as i16,
    );

    comm.set_talking_finished(false);
    comm.responses_mut().clear();
    comm.top_response = None;

    Some((func, response_ref))
}

// ============================================================================
// First speech of an encounter and music fades
// ============================================================================

/// First-call initialization for the alien talk segue: speech graphics,
/// colormap, alien frame, intro transition, music and animations, once per
/// encounter (C `AlienTalkSegue`).
pub fn alien_talk_first_call_init(comm: &mut Comm, cx: &mut Cx<'_>) {
    let enabled = cx.world.data.game.glob_flags & 8 == 0;
    {
        rust_init_speech_graphics(comm);
        c_bridge::set_color_map_from_comm_data(comm);
        c_bridge::draw_alien_frame(comm, 0, 1);
        rust_update_speech_graphics(comm);
        comm_intro_transition(comm, cx.kernel.input_runtime().input());
        c_bridge::play_alien_music(comm, enabled);
        c_bridge::FadeMusic(&cx.kernel.renderer, BACKGROUND as u8, 0);
        c_bridge::init_comm_animations(
            comm,
            cx.kernel.input_runtime().input().now().0,
            &mut cx.world.random,
        );
    };
    cx.world.last_activity &= !0x1000;
}

use crate::comm::ffi::rust_init_speech_graphics;
use crate::comm::ffi::rust_update_speech_graphics;

/// Fade music to foreground volume after talk segue finishes (no lock needed).
/// # Safety
///
/// This is an FFI function called from C. The caller must ensure pointers are valid.
pub fn fade_music_to_foreground_bridge(renderer: &uqm_engine::graphics::renderer::Renderer) {
    c_bridge::FadeMusic(
        renderer,
        FOREGROUND as u8,
        c_bridge::ONE_SECOND_TICKS as i16,
    );
}

// ============================================================================
// Abort and response-phase input
// ============================================================================

pub fn check_abort_external(world: &World) -> bool {
    world.activity() & 0x4000 != 0
}

pub fn check_select_external(input: &InputSession) -> bool {
    input.pulsed().menu[KEY_MENU_SELECT as usize] != 0
}

pub fn check_cancel_external(input: &InputSession) -> bool {
    input.pulsed().menu[KEY_MENU_CANCEL as usize] != 0
}

pub fn check_up_external(input: &InputSession) -> bool {
    input.pulsed().menu[KEY_MENU_UP as usize] != 0
}

pub fn check_down_external(input: &InputSession) -> bool {
    input.pulsed().menu[KEY_MENU_DOWN as usize] != 0
}

pub fn check_left_external(input: &InputSession) -> bool {
    input.pulsed().menu[KEY_MENU_LEFT as usize] != 0
}

pub fn won_last_battle_external(world: &World) -> bool {
    world.activity() & 0xFF == 5
}

/// Run the last replay of the alien's speech (C `DoLastReplay`).
pub fn run_last_replay_bridge(
    comm: &mut Comm,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    timeout: i32,
) {
    dinput::run_last_replay_dinput(comm, cx, io, timeout);
}

/// Fade music to background volume (no lock needed).
#[cfg(not(test))]
pub fn fade_music_to_background_bridge(renderer: &uqm_engine::graphics::renderer::Renderer) {
    c_bridge::FadeMusic(renderer, BACKGROUND as u8, 0);
}

// Test stubs for lock-free external functions (prod versions are cfg(not(test)))
#[cfg(test)]
pub fn run_last_replay_bridge(
    _comm: &mut Comm,
    _cx: &mut uqm_engine::battle::Cx<'_>,
    _io: &mut uqm_engine::observe::Io<'_>,
    _timeout: i32,
) {
}
#[cfg(test)]
pub fn fade_music_to_background_bridge(_renderer: &uqm_engine::graphics::renderer::Renderer) {}

// ---------- track operations ---------------------------------------------------

/// Returns current track number (0 = not playing).
fn playing_track(comm: &Comm) -> u32 {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::PlayingTrack() as u32
    }
    #[cfg(test)]
    {
        if comm.track().is_playing() {
            1
        } else {
            0
        }
    }
}

fn jump_track(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::JumpTrack();
    }
    #[cfg(test)]
    {
        comm.track_mut().stop();
    }
}

fn play_track(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::PlayTrack();
    }
    #[cfg(test)]
    {
        comm.track_mut().start();
    }
}

fn stop_track(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::StopTrack();
    }
    #[cfg(test)]
    {
        comm.track_mut().stop();
    }
}

fn fast_forward(_input: &InputSession, comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        match get_scroll_mode(_input) {
            ScrollMode::Page => c_bridge::FastForward_Page(),
            ScrollMode::Smooth => c_bridge::FastForward_Smooth(),
        }
    }
    #[cfg(test)]
    {
        comm.track_mut().fast_forward_page();
    }
}

fn fast_reverse(_input: &InputSession, comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        match get_scroll_mode(_input) {
            ScrollMode::Page => c_bridge::FastReverse_Page(),
            ScrollMode::Smooth => c_bridge::FastReverse_Smooth(),
        }
    }
    #[cfg(test)]
    {
        comm.track_mut().fast_reverse_page();
    }
}

fn get_scroll_mode(input: &InputSession) -> ScrollMode {
    let v = input.preferences().smooth_scroll;
    if v == 0 {
        ScrollMode::Page
    } else {
        ScrollMode::Smooth
    }
}

// ---------- subtitle / graphics ------------------------------------------------

fn check_subtitles(comm: &mut Comm) {
    #[cfg(not(test))]
    c_bridge::check_subtitles(comm);
    #[cfg(test)]
    {
        let pos = comm.track().position();
        comm.subtitles_mut().update(pos);
    }
}

fn clear_subtitles(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::clear_subtitles(comm);
    }
    #[cfg(test)]
    {
        comm.subtitles_mut().clear();
    }
}

fn update_speech_graphics(comm: &mut Comm) {
    let _ = comm;
    #[cfg(not(test))]
    {
        let now = c_bridge::clock::now_ticks();
        if now < comm.next_speech_time {
            return;
        }
        comm.next_speech_time = now + (840 / 32);

        comm.draw_speech_widgets();
    }
}

fn init_speech_graphics(comm: &mut Comm) {
    let _ = comm;
    #[cfg(not(test))]
    {
        super::speech_graphics::SpeechGraphics::init(comm);
    }
}

fn set_slider_image_frame(comm: &mut Comm, index: u16) {
    let frame = uqm_engine::graphics::drawable::ContextFrame::retain(
        &comm.presentation.renderer,
        comm.presentation.activity_frame,
    )
    .wrapped_frame(index);
    super::oscill_abi::runtime::set_slider_image(comm, frame);
}

/// Ported from c_UpdateAnimations — processes communication animations with
/// context switching, batched graphics, and subtitle redraw.
///
fn do_update_animations(comm: &mut Comm, input: &InputSession, seeking: bool, rng: &mut Stream) {
    comm.apply_phrase_events();
    let do_clear = c_bridge::clear_subtitles_pending(comm);
    let context = comm.animation_context();
    context.with_batch(|| {
        let change = c_bridge::process_comm_animations(
            comm,
            do_clear,
            i32::from(seeking),
            input.now().0,
            rng,
        );
        if change != 0 || do_clear != 0 {
            c_bridge::comm_redraw_subtitles(comm, input.preferences().subtitles != 0);
        }
    });
    c_bridge::reset_clear_subtitles(comm);
}

/// Ported from c_RunCommAnimFrame — one animation frame + sleep.
///
fn do_run_comm_anim_frame(comm: &mut Comm, input: &InputSession, rng: &mut Stream) {
    do_update_animations(comm, input, false, rng);
    uqm_engine::threading::pacing::GameThreadPacer::new(comm.animation_context(), input.clone())
        .sleep_for(840 / 40);
}

// ---------- animation helpers ----------------------------------------------

fn want_talking_anim(comm: &Comm) -> bool {
    comm.data.definition.alien_talk_desc.anim_flags & 16 == 0
}

fn have_talking_anim(comm: &Comm) -> bool {
    comm.data.definition.alien_talk_desc.num_frames > 0
}

fn has_transition_anim(comm: &Comm) -> bool {
    comm.data.definition.alien_transition_desc.num_frames > 0
}

fn set_run_intro_anim(comm: &mut Comm) {
    comm.data.definition.alien_transition_desc.anim_flags |= 32;
}

fn set_run_talking_anim(comm: &mut Comm) {
    comm.data.definition.alien_talk_desc.anim_flags |= 8;
}

fn set_stop_talking_anim(comm: &mut Comm) {
    comm.data.definition.alien_talk_desc.anim_flags |= 64;
}

fn running_intro_anim(comm: &Comm) -> bool {
    comm.data.definition.alien_transition_desc.anim_flags & 32 != 0
}

fn running_talking_anim(comm: &Comm) -> bool {
    comm.data.definition.alien_talk_desc.anim_flags & 8 != 0
}

fn run_comm_anim_frame(_input: &InputSession, comm: &mut Comm, rng: &mut Stream) {
    #[cfg(not(test))]
    {
        let _ = comm;
        do_run_comm_anim_frame(comm, _input, rng);
    }
    #[cfg(test)]
    {
        let now = comm.animation_runtime.last_time.wrapping_add(1);
        super::commanim_abi::runtime::advance_at(comm, now, &mut || rng.next_random());
    }
}

// ---------- music helpers --------------------------------------------------

fn play_alien_music(comm: &mut Comm, enabled: bool) {
    c_bridge::play_alien_music(comm, enabled);
}

fn set_music_background_vol(comm: &mut Comm) {
    c_bridge::FadeMusic(&comm.presentation.renderer, BACKGROUND as u8, 0);
}

fn fade_music_to_foreground(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::FadeMusic(&comm.presentation.renderer, FOREGROUND as u8, 60i16);
    }
    #[cfg(test)]
    {
        let _ = comm;
    }
}

fn fade_music_to_background(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::FadeMusic(&comm.presentation.renderer, BACKGROUND as u8, 60i16);
    }
    #[cfg(test)]
    {
        let _ = comm;
    }
}

// ---------- display / scene setup ------------------------------------------

fn set_colormap(_comm: &mut Comm) {
    #[cfg(not(test))]
    c_bridge::set_color_map_from_comm_data(_comm);
}

fn draw_alien_frame(comm: &mut Comm) {
    #[cfg(not(test))]
    {
        let _ = comm;
        c_bridge::draw_alien_frame(comm, 0, 1);
    }
    #[cfg(test)]
    {
        let _ = comm;
    }
}

/// What `CommIntroTransition` (comm.c:730-767) does for an intro mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntroTransition {
    CrossfadeSpace,
    CrossfadeWindow,
    CrossfadeScreen,
    /// `FadeScreen (FadeAllToColor, fadeTime)` after a fade to black.
    FadeInScreen {
        fade_time: i16,
    },
}

/// Map a `CommIntroMode` value (comm.h:125-131) to its transition.
///
/// # Panics
/// On a value outside the enum, as the C `assert (0 && "Unknown comm intro
/// transition")` does, and on a fade time that does not fit a `SIZE`.
fn intro_transition(mode: u32, fade_time: u32) -> IntroTransition {
    match mode {
        0 => IntroTransition::CrossfadeSpace,
        1 => IntroTransition::CrossfadeWindow,
        2 => IntroTransition::CrossfadeScreen,
        3 => IntroTransition::FadeInScreen {
            fade_time: i16::try_from(fade_time)
                .unwrap_or_else(|_| panic!("comm fade time does not fit a SIZE: {fade_time}")),
        },
        _ => panic!("Unknown comm intro transition: {mode}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_activity_checks_follow_the_supplied_world() {
        let mut world = uqm_engine::World::new();
        let other = uqm_engine::World::new();
        assert!(!check_abort_external(&world));
        assert!(!won_last_battle_external(&world));

        world.set_activity(0x4005);
        assert!(check_abort_external(&world));
        assert!(won_last_battle_external(&world));
        assert!(!check_abort_external(&other));
        assert!(!won_last_battle_external(&other));

        world.set_activity(0x4006);
        assert!(check_abort_external(&world));
        assert!(!won_last_battle_external(&world));
        world.set_activity(5);
        assert!(!check_abort_external(&world));
        assert!(won_last_battle_external(&world));
    }

    #[test]
    fn communication_background_volume_matches_speech_mode() {
        assert_eq!(
            super::communication_background_volume(
                uqm_engine::sound::types::NORMAL_VOLUME as u8,
                0
            ),
            160
        );
        assert_eq!(
            super::communication_background_volume(
                uqm_engine::sound::types::NORMAL_VOLUME as u8,
                1
            ),
            80
        );
    }

    /// Only a highlighted response with a handler is chosen. Otherwise
    /// nothing is said and the offered list stays as it was.
    #[test]
    fn a_response_is_chosen_only_when_it_has_a_handler() {
        let mut comm = Comm::new();
        assert!(select_response(0, &mut comm).is_none());
        comm.add_response(7, "Plain", None);
        assert!(select_response(0, &mut comm).is_none());
        assert_eq!(comm.responses().count(), 1);
        assert_eq!(comm.player_statement.as_c_str(), c"");
    }

    // ---- intro transition (comm.c:730-767) ---------------------------------

    #[test]
    fn every_comm_intro_mode_has_its_c_transition() {
        assert_eq!(
            intro_transition(0, 0),
            IntroTransition::CrossfadeSpace,
            "CIM_CROSSFADE_SPACE"
        );
        assert_eq!(
            intro_transition(1, 0),
            IntroTransition::CrossfadeWindow,
            "CIM_CROSSFADE_WINDOW"
        );
        assert_eq!(
            intro_transition(2, 0),
            IntroTransition::CrossfadeScreen,
            "CIM_CROSSFADE_SCREEN"
        );
    }

    /// After `DoTimePassage` faded the screen to black, the Commander's
    /// conversation brings the colors back with `FadeScreen (FadeAllToColor,
    /// fadeTime)`. Without that fade the whole conversation and the Starbase
    /// menu stay black.
    #[test]
    fn fade_in_screen_intro_fades_all_to_color_over_the_set_time() {
        assert_eq!(
            intro_transition(3, 1680),
            IntroTransition::FadeInScreen { fade_time: 1680 }
        );
    }

    /// `CommIntroTransition` clips `CIM_CROSSFADE_SPACE` to the whole SIS
    /// space window, `(SIS_ORG_X, SIS_ORG_Y, SIS_SCREEN_WIDTH,
    /// SIS_SCREEN_HEIGHT)` = (7, 10, 242, 227). A clip that starts later leaves
    /// strips of the window showing the new screen for the whole fade (#1026).
    #[test]
    fn crossfade_space_clip_is_the_whole_sis_space_window() {
        let rect = sis_space_rect();
        assert_eq!(
            (
                rect.corner.x,
                rect.corner.y,
                rect.extent.width,
                rect.extent.height
            ),
            (7, 10, 242, 227)
        );
    }

    #[test]
    #[should_panic(expected = "Unknown comm intro transition")]
    fn an_unknown_comm_intro_mode_is_an_invariant_failure() {
        let _ = intro_transition(4, 0);
    }
}
