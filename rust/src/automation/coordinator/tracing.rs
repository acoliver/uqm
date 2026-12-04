//! Ordered projection and publication of production observations.

use super::*;

impl AutomationObserver {
    pub(super) fn write_trace(&self, inner: &CoordInner, event: Event<'_>) {
        self.write_action_phase(inner);
        self.write_event(inner, event);
    }

    pub(super) fn write_terminal_trace(&self, inner: &CoordInner) {
        self.write_trace(inner, Event::RunEnd(self.terminal_class()));
    }

    pub(super) fn write_trace_labeled(&self, inner: &CoordInner, label: String) {
        self.write_semantic(inner, Semantic::Diagnostic(label));
    }

    pub(super) fn write_semantic(&self, inner: &CoordInner, semantic: Semantic) {
        self.write_event(inner, Event::Semantic(semantic));
    }

    pub(super) fn write_readiness_trace(
        &self,
        inner: &CoordInner,
        subject: &str,
        observation: &str,
    ) {
        self.write_event(
            inner,
            Event::Readiness {
                proof: ReadinessEvidence {
                    subject: subject.into(),
                    observation: observation.into(),
                },
                frame: None,
            },
        );
    }

    pub(super) fn write_presentation_trace(
        &self,
        inner: &CoordInner,
        frame: &PresentedFrame,
    ) -> bool {
        if let Err(error) = self.parity_present(frame) {
            self.capture_failure(format!("parity presentation: {error}"));
            return true;
        }
        self.write_action_phase(inner);
        self.write_event(
            inner,
            Event::Presentation(crate::automation::capture::presentation_evidence(frame)),
        )
    }

    pub(super) fn write_event(&self, inner: &CoordInner, event: Event<'_>) -> bool {
        self.append_trace(event.project(inner.input_seen, inner.present_seen, self.elapsed_ms()))
    }

    pub(super) fn append_trace(&self, record: TraceRecord) -> bool {
        match self.run.commit.append(record) {
            Ok(()) => false,
            Err(error) => {
                self.capture_failure(error);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_trace_failure_cannot_finalize_success_even_after_success_won_first() {
        for first_terminal in [None, Some(TerminalClass::Success)] {
            let output = tempfile::tempdir().unwrap();
            let script = crate::automation::validate_script(
                crate::automation::parse_script(
                    br#"{"version":1,"name":"trace-failure","steps":[{"action":"finish"}],"budgets":{"max_input_ticks":10,"max_presentations":10,"max_wallclock_seconds":60}}"#,
                    "test.json",
                ).unwrap(), "test.json",
            ).unwrap();
            let observer = AutomationObserver::new(
                script,
                output.path().into(),
                uqm_engine::World::new().activity_control(),
                Default::default(),
                Default::default(),
            );
            if let Some(class) = first_terminal {
                observer.set_terminal(class);
            }
            let mut sink = [0_u8; 0].as_mut_slice();
            let error = observer.run.commit.publish_all(&mut sink).unwrap_err();
            // Seed observations are a real coordinator producer, not a model API.
            observer.seed_value(SeedDomain::NEW_GAME_ID, 0);
            let expected = first_terminal.unwrap_or(TerminalClass::TraceFailure);
            assert_eq!(observer.terminal_class(), Some(expected));
            let final_error = observer.finalize(0).unwrap_err();
            assert!(final_error.contains(&error.to_string()), "{final_error}");
            assert!(observer.enter_callback().is_none());
            assert!(!output.path().join("teardown-complete.json").exists());
            assert!(!output.path().join("trace.jsonl").exists());
            assert!(observer.finalize(0).unwrap_err().contains("more than once"));
        }
    }
}
