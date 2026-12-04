//! Durable run receipts and process status mapping.

use crate::automation::artifact::{write_durable, DurableResult};
use crate::automation::error::AutomationError;
use crate::automation::outcome::TerminalClass;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Map a terminal class to a process exit status.
///
/// Zero only for fully evidenced success; all other outcomes are nonzero.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P05
/// @requirement REQ-EXIT-008
#[must_use]
pub fn map_status(terminal: Option<TerminalClass>, game_result: i32) -> i32 {
    match terminal {
        Some(TerminalClass::Success) | None if game_result == 0 => 0,
        Some(TerminalClass::Success) | None => game_result,
        Some(TerminalClass::CooperativeStop) => 0,
        Some(_) => 1,
    }
}

// ===========================================================================
//  Active teardown receipt (REQ-EXIT-009)
// ===========================================================================

/// Write `teardown-complete.json` as the active receipt.
///
/// Only called after `teardown_subsystems` returns. Created with the durable
/// file helper (create_new → write → flush → sync → close → exclusive publish).
/// Teardown panic/error cannot emit this false receipt.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P05
/// @requirement REQ-EXIT-009
/// Closed receipt containing only facts observed by the child lifecycle.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TeardownReceipt {
    pub schema: String,
    pub terminal: Option<TerminalClass>,
    pub game_status: i32,
    pub process_status: i32,
    pub runtime_finalized: bool,
    pub runtime_deactivated: bool,
    pub callbacks_quiescent: bool,
    pub trace_durable: bool,
}
/// Closed input receipt, shared by the child writer and offline readers.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedScenarioRecord {
    pub scenario: crate::automation::script::ResolvedScenario,
    pub replay_identity: String,
}

impl ResolvedScenarioRecord {
    /// Reject inconsistent metadata or an identity not derived from these inputs.
    pub fn validate(&self) -> Result<(), AutomationError> {
        if self.replay_identity != self.scenario.replay_identity()? {
            return Err(AutomationError::InvalidValue {
                path: "resolved-scenario.json".into(),
                field: "replay_identity",
                reason: "identity differs from resolved scenario inputs".into(),
            });
        }
        Ok(())
    }
}

/// Durably publish the resolved scenario and its replay identity.
///
/// Written before the run starts rather than at teardown: a bundle from a run
/// that died partway must still say what it was attempting, otherwise the
/// failure cannot be attributed to a scenario.
pub fn write_resolved_scenario(
    output_root: &Path,
    scenario: &crate::automation::script::ResolvedScenario,
) -> Result<DurableResult, AutomationError> {
    let record = ResolvedScenarioRecord {
        scenario: scenario.clone(),
        replay_identity: scenario.replay_identity()?,
    };
    let content = serde_json::to_vec(&record).map_err(|error| AutomationError::InvalidJson {
        path: output_root.display().to_string(),
        reason: error.to_string(),
    })?;
    write_durable(output_root, "resolved-scenario", "json", &content)
}

/// Durably publish a typed child teardown receipt.
pub fn write_teardown_receipt(
    output_root: &Path,
    receipt: &TeardownReceipt,
) -> Result<DurableResult, AutomationError> {
    let content = serde_json::to_vec(receipt).map_err(|error| AutomationError::InvalidJson {
        path: output_root.display().to_string(),
        reason: error.to_string(),
    })?;
    write_durable(output_root, "teardown-complete", "json", &content)
}
