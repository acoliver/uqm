//! Response system for alien dialogue
//!
//! Handles player response options during conversations.

use super::{lifecycle::Handler, races::script::PhraseId, Comm};
use uqm_engine::{battle::Cx, observe::Io};

#[cfg(test)]
pub type ResponseFunc = fn(&mut Comm, &mut Cx<'_>, u16);

#[derive(Debug, Clone, Copy)]
pub(crate) enum ResponseAction {
    Authored(Handler),
    #[cfg(test)]
    Fixture(ResponseFunc),
}

impl PartialEq for ResponseAction {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Authored(left), Self::Authored(right)) => left == right,
            #[cfg(test)]
            (Self::Fixture(left), Self::Fixture(right)) => std::ptr::fn_addr_eq(left, right),
            #[cfg(test)]
            _ => false,
        }
    }
}

impl Eq for ResponseAction {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectedResponse {
    phrase: PhraseId,
    action: ResponseAction,
}

impl SelectedResponse {
    pub fn reference(self) -> u16 {
        self.phrase.get()
    }

    pub fn dispatch(self, comm: &mut Comm, cx: &mut Cx<'_>, io: &mut Io<'_>) {
        match self.action {
            ResponseAction::Authored(handler) => handler.dispatch(comm, cx, io, self.reference()),
            #[cfg(test)]
            ResponseAction::Fixture(callback) => callback(comm, cx, self.reference()),
        }
    }
}

/// A response option in a conversation.
#[derive(Debug, Clone)]
pub struct ResponseEntry {
    phrase: PhraseId,
    pub response_text: String,
    pub(crate) action: Option<ResponseAction>,
}

impl ResponseEntry {
    #[cfg(test)]
    pub fn new(reference: u16, text: &str, func: Option<ResponseFunc>) -> Self {
        Self {
            phrase: PhraseId::new(reference).unwrap(),
            response_text: text.into(),
            action: func.map(ResponseAction::Fixture),
        }
    }

    pub fn reference(&self) -> u16 {
        self.phrase.get()
    }

    pub fn selection(&self) -> Option<SelectedResponse> {
        Some(SelectedResponse {
            phrase: self.phrase,
            action: self.action?,
        })
    }

    pub(crate) fn authored(phrase: PhraseId, text: String, handler: Handler) -> Self {
        Self {
            phrase,
            response_text: text,
            action: Some(ResponseAction::Authored(handler)),
        }
    }

    pub fn text_only(reference: u16, text: &str) -> Self {
        Self {
            phrase: PhraseId::new(reference).expect("response must name a phrase"),
            response_text: text.into(),
            action: None,
        }
    }
}

/// Maximum number of response options
pub const MAX_RESPONSES: usize = 8;

/// Response selection system
#[derive(Debug, Default)]
pub struct ResponseSystem {
    /// Available response options
    responses: Vec<ResponseEntry>,
    /// Currently selected response index (-1 for none)
    selected: i32,
    /// Whether responses are currently being displayed
    displaying: bool,
}

impl ResponseSystem {
    /// Create a new response system
    pub fn new() -> Self {
        Self {
            responses: Vec::with_capacity(MAX_RESPONSES),
            selected: -1,
            displaying: false,
        }
    }

    /// Add a response option
    ///
    /// Returns false if maximum responses reached.
    /// Auto-selects index 0 when the first response is added (matches C
    /// DoResponsePhrase which sets cur_response=0 when num_responses==0).
    pub fn add_response(&mut self, entry: ResponseEntry) -> bool {
        if self.responses.len() >= MAX_RESPONSES {
            return false;
        }
        if self.responses.is_empty() {
            self.selected = 0;
        }
        self.responses.push(entry);
        true
    }

    /// Add a response with all parameters
    #[cfg(test)]
    pub fn do_response_phrase(
        &mut self,
        response_ref: u16,
        text: &str,
        func: Option<ResponseFunc>,
    ) -> bool {
        self.add_response(ResponseEntry::new(response_ref, text, func))
    }

    /// Clear all responses
    pub fn clear(&mut self) {
        self.responses.clear();
        self.selected = -1;
        self.displaying = false;
    }

    /// Get all responses
    pub fn responses(&self) -> &[ResponseEntry] {
        &self.responses
    }

    /// Resolve only offered, callable responses. Names belong to the active race's table.
    pub fn offered_index(
        &self,
        phrase: &str,
        name: impl Fn(u16) -> Option<String>,
    ) -> Result<usize, String> {
        self.choices(name).index(phrase)
    }

    pub fn choices(
        &self,
        name: impl Fn(u16) -> Option<String>,
    ) -> uqm_engine::observe::ResponseChoices {
        uqm_engine::observe::ResponseChoices(
            self.responses
                .iter()
                .map(|response| response.action.and_then(|_| name(response.reference())))
                .collect(),
        )
    }

    /// Get number of responses
    pub fn count(&self) -> usize {
        self.responses.len()
    }

    /// Check if there are any responses
    pub fn is_empty(&self) -> bool {
        self.responses.is_empty()
    }

    /// Get a response by index
    pub fn get(&self, index: usize) -> Option<&ResponseEntry> {
        self.responses.get(index)
    }

    /// Get currently selected index
    pub fn selected(&self) -> i32 {
        self.selected
    }

    /// Set selected response
    pub fn select(&mut self, index: i32) -> bool {
        if index < 0 || index as usize >= self.responses.len() {
            return false;
        }
        self.selected = index;
        true
    }

    /// Move selection up
    pub fn select_prev(&mut self) -> bool {
        if self.responses.is_empty() {
            return false;
        }

        if self.selected <= 0 {
            self.selected = (self.responses.len() - 1) as i32;
        } else {
            self.selected -= 1;
        }
        true
    }

    /// Move selection down
    pub fn select_next(&mut self) -> bool {
        if self.responses.is_empty() {
            return false;
        }

        self.selected = (self.selected + 1) % self.responses.len() as i32;
        true
    }

    /// Get the currently selected response
    pub fn get_selected(&self) -> Option<&ResponseEntry> {
        if self.selected < 0 {
            return None;
        }
        self.responses.get(self.selected as usize)
    }

    /// Start displaying responses
    pub fn start_display(&mut self) {
        self.displaying = true;
        if !self.responses.is_empty() && self.selected < 0 {
            self.selected = 0;
        }
    }

    /// Stop displaying responses
    pub fn stop_display(&mut self) {
        self.displaying = false;
    }

    /// Check if displaying
    pub fn is_displaying(&self) -> bool {
        self.displaying
    }

    /// Execute the selected response's callback, passing the response_ref.
    ///
    /// Returns the response_ref of the selected response if a callback was
    /// invoked, or None if no response is selected or it has no callback.
    pub fn execute_selected(
        &self,
        comm: &mut Comm,
        cx: &mut uqm_engine::battle::Cx<'_>,
    ) -> Option<u16> {
        let response = self.get_selected()?;
        let choice = response.selection()?;
        choice.dispatch(
            comm,
            cx,
            &mut Io {
                observer: &mut uqm_engine::observe::Unobserved,
            },
        );
        Some(choice.reference())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_callback(_comm: &mut Comm, _cx: &mut uqm_engine::battle::Cx<'_>, _ref: u16) {}

    #[test]
    #[should_panic(expected = "response belongs to a different dialogue script")]
    fn a_selected_phrase_cannot_dispatch_into_a_different_script() {
        crate::comm::with_test_context(|cx| {
            let mut comm = Comm::new();
            comm.data.script = Some(crate::comm::locdata::DialogueKind::Starbas);
            let entry = ResponseEntry::authored(
                PhraseId::new(1).unwrap(),
                "Goodbye".into(),
                super::super::races::comandr::Handler::ByeBye.into(),
            );
            entry.selection().unwrap().dispatch(
                &mut comm,
                cx,
                &mut Io {
                    observer: &mut uqm_engine::observe::Unobserved,
                },
            );
        });
    }

    #[test]
    fn test_response_entry_new() {
        let entry = ResponseEntry::new(1, "Hello", Some(test_callback));
        assert_eq!(entry.reference(), 1);
        assert_eq!(entry.response_text, "Hello");
        assert!(entry.action.is_some());
    }

    #[test]
    fn test_response_entry_text_only() {
        let entry = ResponseEntry::text_only(2, "Goodbye");
        assert_eq!(entry.reference(), 2);
        assert_eq!(entry.response_text, "Goodbye");
        assert!(entry.action.is_none());
    }

    #[test]
    fn test_response_system_new() {
        let sys = ResponseSystem::new();
        assert!(sys.is_empty());
        assert_eq!(sys.count(), 0);
        assert_eq!(sys.selected(), -1);
    }

    #[test]
    fn test_add_response() {
        let mut sys = ResponseSystem::new();
        assert!(sys.add_response(ResponseEntry::text_only(1, "Option 1")));
        assert!(sys.add_response(ResponseEntry::text_only(2, "Option 2")));

        assert_eq!(sys.count(), 2);
        assert!(!sys.is_empty());
    }

    #[test]
    fn test_max_responses() {
        let mut sys = ResponseSystem::new();

        for i in 1..=MAX_RESPONSES {
            assert!(sys.add_response(ResponseEntry::text_only(i as u16, "Option")));
        }

        // Should fail at max
        assert!(!sys.add_response(ResponseEntry::text_only(99, "Extra")));
        assert_eq!(sys.count(), MAX_RESPONSES);
    }

    #[test]
    fn test_clear() {
        let mut sys = ResponseSystem::new();
        sys.add_response(ResponseEntry::text_only(1, "Option"));
        sys.select(0);
        sys.start_display();

        sys.clear();

        assert!(sys.is_empty());
        assert_eq!(sys.selected(), -1);
        assert!(!sys.is_displaying());
    }

    #[test]
    fn test_select() {
        let mut sys = ResponseSystem::new();
        sys.add_response(ResponseEntry::text_only(1, "A"));
        sys.add_response(ResponseEntry::text_only(2, "B"));
        sys.add_response(ResponseEntry::text_only(3, "C"));

        assert!(sys.select(1));
        assert_eq!(sys.selected(), 1);
        assert_eq!(sys.get_selected().unwrap().response_text, "B");

        // Invalid selection
        assert!(!sys.select(-1));
        assert!(!sys.select(10));
    }

    #[test]
    fn test_select_prev_next() {
        let mut sys = ResponseSystem::new();
        sys.add_response(ResponseEntry::text_only(1, "A"));
        sys.add_response(ResponseEntry::text_only(2, "B"));
        sys.add_response(ResponseEntry::text_only(3, "C"));

        sys.select(0);

        sys.select_next();
        assert_eq!(sys.selected(), 1);

        sys.select_next();
        assert_eq!(sys.selected(), 2);

        sys.select_next(); // Wrap around
        assert_eq!(sys.selected(), 0);

        sys.select_prev(); // Wrap around backwards
        assert_eq!(sys.selected(), 2);
    }

    #[test]
    fn test_select_prev_next_empty() {
        let mut sys = ResponseSystem::new();
        assert!(!sys.select_next());
        assert!(!sys.select_prev());
    }

    #[test]
    fn test_display_state() {
        let mut sys = ResponseSystem::new();
        sys.add_response(ResponseEntry::text_only(1, "A"));

        assert!(!sys.is_displaying());

        sys.start_display();
        assert!(sys.is_displaying());
        assert_eq!(sys.selected(), 0); // Auto-selects first

        sys.stop_display();
        assert!(!sys.is_displaying());
    }

    #[test]
    fn test_do_response_phrase() {
        let mut sys = ResponseSystem::new();
        assert!(sys.do_response_phrase(1, "Hello", None));
        assert!(sys.do_response_phrase(2, "Goodbye", Some(test_callback)));

        assert_eq!(sys.count(), 2);
        assert!(sys.get(1).unwrap().action.is_some());
    }

    use std::sync::atomic::{AtomicU16, Ordering};
    static CALLBACK_ARG: AtomicU16 = AtomicU16::new(0);

    fn recording_callback(
        _comm: &mut Comm,
        _cx: &mut uqm_engine::battle::Cx<'_>,
        response_ref: u16,
    ) {
        CALLBACK_ARG.store(response_ref, Ordering::SeqCst);
    }

    #[test]
    fn test_execute_selected_passes_response_ref() {
        let mut owner = Comm::new();
        let comm = &mut owner;
        CALLBACK_ARG.store(0, Ordering::SeqCst);
        let mut sys = ResponseSystem::new();
        sys.do_response_phrase(42, "Test", Some(recording_callback));
        sys.start_display();

        let result = crate::comm::with_test_context(|cx| sys.execute_selected(comm, cx));
        assert_eq!(result, Some(42));
        assert_eq!(CALLBACK_ARG.load(Ordering::SeqCst), 42);
    }

    #[test]
    fn test_get_response() {
        let mut sys = ResponseSystem::new();
        sys.add_response(ResponseEntry::text_only(1, "First"));
        sys.add_response(ResponseEntry::text_only(2, "Second"));

        assert_eq!(sys.get(0).unwrap().response_text, "First");
        assert_eq!(sys.get(1).unwrap().response_text, "Second");
        assert!(sys.get(5).is_none());
    }

    #[test]
    fn test_responses_slice() {
        let mut sys = ResponseSystem::new();
        sys.add_response(ResponseEntry::text_only(1, "A"));
        sys.add_response(ResponseEntry::text_only(2, "B"));

        let responses = sys.responses();
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[0].reference(), 1);
        assert_eq!(responses[1].reference(), 2);
    }
}

#[cfg(test)]
mod phrase_selection_tests {
    use super::*;
    fn callback(_comm: &mut Comm, _cx: &mut uqm_engine::battle::Cx<'_>, _: u16) {}
    fn name(reference: u16) -> Option<String> {
        match reference {
            55 => Some("we_will_transfer_now".into()),
            56 => Some("what_will_you_give_us".into()),
            _ => None,
        }
    }
    #[test]
    fn phrase_selection_tracks_identity_when_commander_options_move() {
        for references in [[55, 56], [56, 55]] {
            let mut responses = ResponseSystem::new();
            for reference in references {
                responses.add_response(ResponseEntry::new(
                    reference,
                    "localized text",
                    Some(callback),
                ));
            }
            let index = responses
                .offered_index("we_will_transfer_now", name)
                .unwrap();
            assert_eq!(responses.get(index).unwrap().reference(), 55);
            assert!(responses.offered_index("not_offered", name).is_err());
        }
    }
    #[test]
    fn absent_disabled_and_ambiguous_choices_never_select_another_response() {
        let mut responses = ResponseSystem::new();
        responses.add_response(ResponseEntry::text_only(55, "disabled"));
        assert!(responses
            .offered_index("we_will_transfer_now", name)
            .is_err());
        responses.clear();
        for _ in 0..2 {
            responses.add_response(ResponseEntry::new(55, "duplicate", Some(callback)));
        }
        assert!(responses
            .offered_index("we_will_transfer_now", name)
            .unwrap_err()
            .contains("ambiguous"));
    }
}
