//! Communication state management
//!
//! State retained by one synchronous conversation.

use super::encounter::EncounterState;
use super::phrase_state::PhraseState;
use super::response::ResponseSystem;
use super::segue::Segue;
use super::speech_graphics::SpeechGraphics;
use super::types::{CommData, CommError, CommIntroMode, CommResult};

type PhraseEvents = std::sync::Arc<parking_lot::Mutex<Vec<fn(&mut Comm)>>>;

/// Communication state
pub struct Comm {
    pub(crate) phrase_files: Option<uqm_engine::io::Dir>,
    pub(crate) presentation: super::presentation::Presentation,
    phrase_events: PhraseEvents,
    pub(crate) race_scratch: super::races::RuntimeScratch,
    pub(crate) data: super::locdata::SessionData,
    #[cfg(test)]
    pub(crate) finish_probe: super::dispatch::FinishProbe,
    pub options: super::CommOptions,
    pub(crate) scope: super::oscill_abi::runtime::RuntimeState,
    pub(crate) display: super::comm_abi::RuntimeState,
    pub(crate) animation_runtime: super::commanim_abi::runtime::RuntimeState,
    /// What the player last said this encounter (C `phrase_buf`, comm.c:943),
    /// shown again on replay and in the conversation summary.
    pub(crate) player_statement: std::ffi::CString,
    /// Whether communication is initialized
    initialized: bool,

    /// Current alien data
    comm_data: Option<CommData>,

    /// Response system
    responses: ResponseSystem,

    /// Whether talking has finished
    talking_finished: bool,

    /// Intro mode
    intro_mode: CommIntroMode,

    /// Fade time in ticks
    fade_time: u32,

    /// Whether input is paused
    input_paused: bool,

    /// Phrase enable/disable state (encounter-local)
    phrase_state: PhraseState,

    /// Segue state (controls encounter exit behavior)
    segue: Segue,

    /// Encounter lifecycle state (callback tracking, resource handles).
    /// @plan PLAN-20260314-COMM.P08
    pub encounter: EncounterState,

    /// Whether alien_talk_segue has made its first call this encounter.
    /// Tracks the `pCurInputState->Initialized` flag from C AlienTalkSegue.
    /// @plan PLAN-20260314-COMM.P09
    pub first_talk_call: bool,

    /// Index of the topmost visible response in the scrolled response list.
    /// Matches C ENCOUNTER_STATE.top_response (~0 = not yet initialized).
    /// @plan PLAN-20260314-COMM.P09
    pub top_response: Option<u8>,

    /// Saved deadline for the next PlayerResponseInput sleep, matching
    /// C ENCOUNTER_STATE.NextTime (zeroed at encounter start by HailAlien).
    pub next_response_deadline: u32,

    /// Speech graphics state (oscilloscope + slider).
    /// @plan PLAN-20260314-COMM.P10
    speech_graphics: SpeechGraphics,
}

impl Default for Comm {
    fn default() -> Self {
        Self::new()
    }
}

impl Comm {
    /// Create a new communication state
    pub fn new() -> Self {
        Self {
            phrase_files: None,
            presentation: Default::default(),
            phrase_events: Default::default(),
            race_scratch: Default::default(),
            data: Default::default(),
            #[cfg(test)]
            finish_probe: Default::default(),
            options: Default::default(),
            scope: Default::default(),
            display: Default::default(),
            animation_runtime: Default::default(),
            player_statement: Default::default(),
            initialized: false,
            comm_data: None,
            responses: ResponseSystem::new(),
            talking_finished: false,
            intro_mode: CommIntroMode::Default,
            fade_time: 0,
            input_paused: false,
            phrase_state: PhraseState::new(),
            segue: Segue::default(),
            encounter: EncounterState::new(),
            first_talk_call: false,
            top_response: None,
            next_response_deadline: 0,
            speech_graphics: SpeechGraphics::new(),
        }
    }

    pub(crate) fn queue_phrase_callback(
        &self,
        callback: super::glue::PhraseCallback,
    ) -> Option<std::sync::Arc<dyn Fn(i32) + Send + Sync>> {
        callback.map(|callback| {
            let events = self.phrase_events.clone();
            std::sync::Arc::new(move |_| events.lock().push(callback))
                as std::sync::Arc<dyn Fn(i32) + Send + Sync>
        })
    }

    pub(crate) fn apply_phrase_events(&mut self) {
        let events = std::mem::take(&mut *self.phrase_events.lock());
        for event in events {
            event(self);
        }
    }

    pub fn with_options(options: super::CommOptions) -> Self {
        let mut comm = Self::new();
        if let Some(window) = options.window {
            comm.display.window = window;
        }
        comm.set_intro_mode(CommIntroMode::from(options.intro.0));
        comm.set_fade_time(options.intro.1);
        comm.options = options;
        comm.initialized = true;
        comm
    }

    /// Initialize communication
    pub fn init(&mut self) -> CommResult<()> {
        if self.initialized {
            return Err(CommError::AlreadyInitialized);
        }

        self.initialized = true;
        Ok(())
    }

    /// Uninitialize communication
    pub fn uninit(&mut self) {
        self.clear();
        self.initialized = false;
    }

    /// Check if initialized
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Reset for a new encounter's hail, keeping the intro transition that
    /// the caller set before `InitCommunication`. In the C game
    /// `SetCommIntroMode` precedes the hail and only `CommIntroTransition`
    /// resets the mode (comm.c:730-767, 1357-1362).
    pub fn reset_for_encounter(&mut self) {
        let (intro_mode, fade_time) = (self.intro_mode, self.fade_time);
        self.clear();
        self.intro_mode = intro_mode;
        self.fade_time = fade_time;
    }

    /// Clear all state (but stay initialized)
    pub fn clear(&mut self) {
        self.comm_data = None;
        self.player_statement = Default::default();
        self.responses.clear();
        self.talking_finished = false;
        self.intro_mode = CommIntroMode::Default;
        self.fade_time = 0;
        self.input_paused = false;
        self.phrase_state.reset();
        self.segue = Segue::default();
        self.encounter.reset();
        self.first_talk_call = false;
        self.top_response = None;
        self.next_response_deadline = 0;
        self.speech_graphics.clear();
    }

    /// Install the descriptor and its typed conversation view together.
    pub fn install_descriptor(&mut self, data: super::locdata::SessionData) {
        self.set_comm_data(super::locdata::session_view(&data));
        self.data = data;
    }

    /// Set communication data for current encounter
    pub fn set_comm_data(&mut self, data: CommData) {
        self.comm_data = Some(data);
    }

    /// Get communication data
    pub fn comm_data(&self) -> Option<&CommData> {
        self.comm_data.as_ref()
    }

    /// Get mutable communication data
    pub fn comm_data_mut(&mut self) -> Option<&mut CommData> {
        self.comm_data.as_mut()
    }

    /// Clear communication data (encounter teardown — resources already freed)
    pub fn clear_comm_data(&mut self) {
        self.comm_data = None;
    }

    // Response management

    /// Get response system
    pub fn responses(&self) -> &ResponseSystem {
        &self.responses
    }

    /// Get mutable response system
    pub fn responses_mut(&mut self) -> &mut ResponseSystem {
        &mut self.responses
    }

    /// Add a response option
    #[cfg(test)]
    pub fn add_response(
        &mut self,
        response_ref: u16,
        text: &str,
        func: Option<super::response::ResponseFunc>,
    ) -> bool {
        self.responses.do_response_phrase(response_ref, text, func)
    }

    /// Display responses
    pub fn display_responses(&mut self) {
        self.responses.start_display();
    }

    /// Clear responses
    pub fn clear_responses(&mut self) {
        self.responses.clear();
    }

    /// Select next response
    pub fn select_next_response(&mut self) -> bool {
        self.responses.select_next()
    }

    /// Select previous response
    pub fn select_prev_response(&mut self) -> bool {
        self.responses.select_prev()
    }

    /// Get selected response index
    pub fn selected_response(&self) -> i32 {
        self.responses.selected()
    }

    // State queries

    /// Check if talking has finished
    pub fn is_talking_finished(&self) -> bool {
        self.talking_finished
    }

    /// Set talking finished
    pub fn set_talking_finished(&mut self, finished: bool) {
        self.talking_finished = finished;
    }

    /// Get intro mode
    pub fn intro_mode(&self) -> CommIntroMode {
        self.intro_mode
    }

    /// Set intro mode
    pub fn set_intro_mode(&mut self, mode: CommIntroMode) {
        self.intro_mode = mode;
    }

    pub fn set_intro_transition(&mut self, mode: CommIntroMode, duration: u32) {
        self.intro_mode = mode;
        self.fade_time = duration;
    }

    pub(crate) fn set_talking_animation(&mut self, enabled: bool) {
        if enabled {
            self.data.definition.alien_talk_desc.anim_flags &= !16;
        } else {
            self.data.definition.alien_talk_desc.anim_flags |= 16;
        }
    }

    pub(crate) fn set_ambient_animation(&mut self, index: usize, enabled: bool) {
        let flags = &mut self.data.definition.alien_ambient_array[index].anim_flags;
        if enabled {
            *flags &= !super::races::script::ANIM_DISABLED;
        } else {
            *flags |= super::races::script::ANIM_DISABLED;
        }
    }

    /// Get fade time
    pub fn fade_time(&self) -> u32 {
        self.fade_time
    }

    /// Set fade time
    pub fn set_fade_time(&mut self, time: u32) {
        self.fade_time = time;
    }

    /// Check if input is paused
    pub fn is_input_paused(&self) -> bool {
        self.input_paused
    }

    /// Set input paused
    pub fn set_input_paused(&mut self, paused: bool) {
        self.input_paused = paused;
    }

    // Phrase state management

    /// Check if a phrase is enabled (not disabled this encounter).
    pub fn phrase_enabled(&self, index: i32) -> bool {
        self.phrase_state.is_enabled(index)
    }

    /// Disable a phrase for the remainder of this encounter.
    pub fn disable_phrase(&mut self, index: i32) {
        self.phrase_state.disable(index);
    }

    /// Get phrase state (for direct access in glue functions).
    pub fn phrase_state(&self) -> &PhraseState {
        &self.phrase_state
    }

    // Segue management

    /// Get current segue.
    pub fn get_segue(&self) -> Segue {
        self.segue
    }

    /// Set segue for encounter exit.
    pub fn set_segue(&mut self, segue: Segue) {
        self.segue = segue;
    }

    // Speech graphics

    /// Get speech graphics state.
    pub fn speech_graphics(&self) -> &SpeechGraphics {
        &self.speech_graphics
    }

    /// Get mutable speech graphics state.
    pub fn speech_graphics_mut(&mut self) -> &mut SpeechGraphics {
        &mut self.speech_graphics
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn conversation_state_is_independent_and_persists_between_frames() {
        let mut first = Comm::new();
        let mut second = Comm::new();
        first.init().unwrap();
        second.init().unwrap();
        first.add_response(17, "First conversation", None);
        first.disable_phrase(9);
        first.top_response = Some(0);
        first.set_intro_mode(CommIntroMode::from(3));
        first.set_fade_time(1680);
        second.add_response(23, "Second conversation", None);
        second.clear_responses();
        assert_eq!(first.responses().count(), 1);
        assert_eq!(first.responses().get(0).unwrap().reference(), 17);
        assert!(!first.phrase_enabled(9));
        assert!(second.phrase_enabled(9));
        assert_eq!(first.top_response, Some(0));
        assert_eq!(first.fade_time(), 1680);
        assert_eq!(second.fade_time(), 0);
        first.player_statement = c"Who are you?".into();
        first.race_scratch.slyland_choices[0] = 17;
        first.race_scratch.last_alien = 5;
        assert_eq!(second.player_statement.as_c_str(), c"");
        assert_eq!(second.race_scratch.slyland_choices, [0; 5]);
        assert_eq!(second.race_scratch.last_alien, 0);
        assert!(second.race_scratch.druuge.is_none());
        assert!(second.race_scratch.mycon.is_none());
        assert!(second.race_scratch.melnorm.is_none());
        assert!(second.race_scratch.spathi.is_none());
        assert!(second.race_scratch.starbas.is_none());
        first.reset_for_encounter();
        assert_eq!(first.responses().count(), 0);
        assert_eq!(
            first.player_statement.as_c_str(),
            c"",
            "a new hail starts with nothing said (comm.c:1233)"
        );
        assert!(first.phrase_enabled(9));
        assert_eq!(first.intro_mode(), CommIntroMode::from(3));
        assert_eq!(first.fade_time(), 1680);
        assert!(second.is_initialized());
    }

    #[test]
    #[serial]
    fn test_comm_state_new() {
        let state = Comm::new();
        assert!(!state.is_initialized());
    }

    #[test]
    #[serial]
    fn test_comm_init_uninit() {
        let mut state = Comm::new();

        assert!(state.init().is_ok());
        assert!(state.is_initialized());

        // Double init should fail
        assert!(matches!(state.init(), Err(CommError::AlreadyInitialized)));

        state.uninit();
        assert!(!state.is_initialized());
    }

    #[test]
    #[serial]
    fn test_global_init_uninit() {
        let mut comm = Comm::new();

        assert!(comm.init().is_ok());
        assert!(comm.is_initialized());

        comm.uninit();
        assert!(!comm.is_initialized());
    }

    #[test]
    #[serial]
    fn test_comm_data() {
        let mut state = Comm::new();

        let data = CommData::new();
        state.set_comm_data(data);

        assert!(state.comm_data().is_some());
    }

    #[test]
    #[serial]
    fn test_response_management() {
        let mut state = Comm::new();

        assert!(state.add_response(1, "Option A", None));
        assert!(state.add_response(2, "Option B", None));

        assert_eq!(state.responses().count(), 2);

        state.display_responses();
        assert!(state.responses().is_displaying());
        assert_eq!(state.selected_response(), 0);

        assert!(state.select_next_response());
        assert_eq!(state.selected_response(), 1);

        state.clear_responses();
        assert!(state.responses().is_empty());
    }

    #[test]
    #[serial]
    fn test_talking_state() {
        let mut state = Comm::new();

        assert!(!state.is_talking_finished());

        state.set_talking_finished(true);
        assert!(state.is_talking_finished());
    }

    #[test]
    #[serial]
    fn test_intro_mode() {
        let mut state = Comm::new();

        assert_eq!(state.intro_mode(), CommIntroMode::Default);

        state.set_intro_mode(CommIntroMode::FadeIn);
        assert_eq!(state.intro_mode(), CommIntroMode::FadeIn);
    }

    #[test]
    #[serial]
    fn test_fade_time() {
        let mut state = Comm::new();

        state.set_fade_time(30);
        assert_eq!(state.fade_time(), 30);
    }

    #[test]
    #[serial]
    fn test_input_paused() {
        let mut state = Comm::new();

        assert!(!state.is_input_paused());

        state.set_input_paused(true);
        assert!(state.is_input_paused());
    }

    #[test]
    #[serial]
    fn test_clear() {
        let mut state = Comm::new();
        state.init().unwrap();

        state.set_comm_data(CommData::new());
        state.add_response(1, "Test", None);
        state.set_fade_time(30);

        state.clear();

        assert!(state.comm_data().is_none());
        assert!(state.responses().is_empty());
        assert_eq!(state.fade_time(), 0);
        // Should still be initialized
        assert!(state.is_initialized());
    }

    #[test]
    #[serial]
    fn reset_for_encounter_keeps_the_intro_transition_set_before_the_hail() {
        // `SetCommIntroMode (CIM_FADE_IN_SCREEN, ...)` runs before
        // `InitCommunication`, and only `CommIntroTransition` consumes it
        // (comm.c:730-767), so the hail's own state reset must not drop it.
        let mut state = Comm::new();
        state.init().unwrap();
        state.set_comm_data(CommData::new());
        state.add_response(1, "Test", None);
        state.set_intro_mode(CommIntroMode::from(3));
        state.set_fade_time(1680);

        state.reset_for_encounter();

        assert!(state.comm_data().is_none());
        assert!(state.responses().is_empty());
        assert_eq!(state.intro_mode(), CommIntroMode::from(3));
        assert_eq!(state.fade_time(), 1680);
        assert!(state.is_initialized());
    }
}

#[cfg(test)]
mod session_owner_tests {
    use super::*;

    #[test]
    fn playback_callbacks_follow_the_owner_after_a_move_and_repeat_on_seek() {
        fn speaker(comm: &mut Comm) {
            comm.data.definition.alien_text_baseline.x += 1;
        }
        let first = Comm::new();
        let second = Comm::new();
        assert!(first.queue_phrase_callback(None).is_none());
        let callback = first.queue_phrase_callback(Some(speaker)).unwrap();
        callback(0);
        callback(17);
        assert_eq!(first.data.definition.alien_text_baseline.x, 0);
        let mut moved = Box::new(first);
        moved.apply_phrase_events();
        assert_eq!(moved.data.definition.alien_text_baseline.x, 2);
        assert_eq!(second.data.definition.alien_text_baseline.x, 0);
        moved.apply_phrase_events();
        assert_eq!(moved.data.definition.alien_text_baseline.x, 2);
        callback(0);
        moved.apply_phrase_events();
        assert_eq!(moved.data.definition.alien_text_baseline.x, 3);
        drop(moved);
        callback(17);
        assert_eq!(second.data.definition.alien_text_baseline.x, 0);
    }

    #[test]
    #[serial_test::serial]
    fn credits_options_preserve_the_window_and_skip_both_native_widgets() {
        let window = super::super::locdata::CRect {
            corner: super::super::locdata::CPoint { x: 31, y: 47 },
            width: 212,
            height: 109,
        };
        let mut comm = Comm::with_options(super::super::CommOptions {
            oscilloscope: false,
            slider: false,
            window: Some(window),
            intro: (2, 840),
        });
        assert!(comm.is_initialized());
        super::super::oscill_abi::runtime::draw_oscilloscope(&mut comm);
        super::super::oscill_abi::runtime::draw_slider(&mut comm);
        assert!(comm.scope.scope_work.is_none());
        assert_eq!(comm.scope.last_offset, None);
        assert_eq!(
            (comm.display.window.corner.x, comm.display.window.corner.y),
            (31, 47)
        );
        assert_eq!(
            (comm.display.window.width, comm.display.window.height),
            (212, 109)
        );
        assert_eq!(comm.intro_mode() as u32, 2);
        assert_eq!(comm.fade_time(), 840);
    }
}
