//! Boundary observers share the coordinator's lifetime, not another global slot.

use super::*;

impl AutomationObserver {
    pub(super) fn trace_initialization_failed<T, E: std::fmt::Display>(
        result: &Result<T, E>,
        name: &str,
    ) -> bool {
        if let Err(error) = result {
            eprintln!("automation: cannot create {name} trace journal: {error}");
            true
        } else {
            false
        }
    }

    pub(super) fn watchdog_limits(budgets: &super::super::script::Budgets) -> WatchdogLimits {
        #[cfg(feature = "debug-process")]
        let native_ticks = super::super::native_window::active_native_window_config()
            .and_then(|config| config.runtime_contract.expected_input_ticks);
        #[cfg(not(feature = "debug-process"))]
        let native_ticks = None;
        let max_wallclock = native_wall_deadline(
            Duration::from_secs(budgets.max_wallclock_seconds),
            native_ticks,
        )
        .unwrap_or_else(|error| panic!("invalid native timing contract: {error}"));
        WatchdogLimits {
            max_input_ticks: budgets.max_input_ticks,
            max_presentations: budgets.max_presentations,
            max_wallclock,
            max_startup: Duration::from_secs(budgets.startup_seconds()),
            max_idle: Duration::from_secs(budgets.idle_seconds()),
        }
    }

    pub(super) fn write_action_phase(&self, inner: &CoordInner) {
        if !uqm_engine::host::is_replay() {
            return;
        }
        let index = inner.sched_state.step_index;
        let action = self.actions.get(index).map_or_else(
            || "end".to_string(),
            |action| {
                serde_json::to_value(action)
                    .unwrap_or_else(|error| panic!("serialize script action: {error}"))["action"]
                    .as_str()
                    .unwrap_or_else(|| panic!("serialized Action has no action name"))
                    .to_string()
            },
        );
        self.write_trace_labeled(
            inner,
            format!(
                "action_phase:step={index}:action={action}:phase={:?}",
                inner.sched_state.phase
            ),
        );
    }
    pub(super) fn create_parity(
        output: &std::path::Path,
    ) -> std::io::Result<Option<Mutex<super::super::parity::Journal>>> {
        if !uqm_engine::host::is_replay() || std::env::var_os("UQM_PARITY").is_none() {
            return Ok(None);
        }
        let journal = super::super::parity::Journal::create(output)?;
        Ok(Some(Mutex::new(journal)))
    }

    /// The parity journal's event log, for the observed game to record into.
    pub fn parity_sink(&self) -> Option<uqm_engine::collections::observation::Sink> {
        let _callback = self.enter_callback()?;
        self.parity
            .as_ref()
            .map(|journal| journal.lock().sink().clone())
    }

    pub(super) fn parity_present(
        &self,
        frame: &uqm_engine::graphics::presented_frame::PresentedFrame,
    ) -> std::io::Result<()> {
        if let Some(journal) = &self.parity {
            journal.lock().present(frame)?;
        }
        Ok(())
    }

    fn parity_failure(&self, boundary: &str, error: std::io::Error) {
        eprintln!("automation: parity {boundary} failed: {error}");
        self.run.commit.fail(error);
        self.set_terminal(TerminalClass::TraceFailure);
    }

    pub fn parity_checkpoint(&self, cx: &uqm_engine::battle::Cx<'_>, boundary: &str) {
        let Some(_callback) = self.enter_callback() else {
            return;
        };
        let coord = self;
        if coord.terminal_class().is_some() {
            return;
        }
        let Some(journal) = &coord.parity else {
            return;
        };
        let result = super::super::parity_state::checkpoint(cx, &mut journal.lock(), boundary);
        if let Err(error) = result {
            coord.parity_failure(boundary, error);
        }
    }

    pub fn parity_input(&self, activity: u16) {
        let Some(_callback) = self.enter_callback() else {
            return;
        };
        let coord = self;
        let Some(journal) = &coord.parity else {
            return;
        };
        let Some(count) = coord.inner.try_lock().map(|inner| inner.input_seen) else {
            self.reject_reentry();
            return;
        };
        let keys = super::super::input_ffi::current_inputs(&self.input);
        let result = journal.lock().input(
            count,
            activity,
            &format!("menu={:?};players={:?}", keys.menu, keys.key),
        );
        if let Err(error) = result {
            coord.parity_failure("input", error);
        }
    }
}

/// The declared budget is the floor because fixed native costs (readiness barriers,
/// checkpoint acknowledgements) do not scale with input ticks, so a tick-proportional
/// budget alone can be too short for a valid short script.
fn native_wall_deadline(declared: Duration, native_ticks: Option<u64>) -> Result<Duration, String> {
    match native_ticks {
        None => Ok(declared),
        Some(ticks) => Ok(declared.max(super::super::native_timing::wall_budget(ticks)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_deadline_keeps_declared_budget_for_short_scripts() {
        assert_eq!(
            native_wall_deadline(Duration::from_secs(120), Some(196)).unwrap(),
            Duration::from_secs(120)
        );
    }

    #[test]
    fn native_deadline_uses_tick_budget_for_long_scripts() {
        assert_eq!(
            native_wall_deadline(Duration::from_secs(1800), Some(39_771)).unwrap(),
            Duration::from_millis(2_485_688)
        );
    }

    #[test]
    fn native_deadline_keeps_declared_budget_for_single_tick_script() {
        assert_eq!(
            native_wall_deadline(Duration::from_secs(30), Some(1)).unwrap(),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn native_deadline_without_recorded_ticks_is_declared_budget() {
        assert_eq!(
            native_wall_deadline(Duration::from_secs(120), None).unwrap(),
            Duration::from_secs(120)
        );
    }

    #[test]
    fn native_deadline_rejects_invalid_timing_contract() {
        assert!(native_wall_deadline(Duration::from_secs(120), Some(0)).is_err());
        assert!(native_wall_deadline(Duration::from_secs(120), Some(u64::MAX)).is_err());
    }
}
