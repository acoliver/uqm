use super::*;

/// Schema identifier for the resolved scenario recorded in a proof bundle.
pub const RESOLVED_SCENARIO_SCHEMA: &str = "uqm-resolved-scenario-v2";

/// The complete resolved scenario input. Its digest establishes input identity,
/// not equality of observed outcomes or presented pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedScenario {
    pub schema: String,
    pub scenario_version: u64,
    pub name: String,
    pub fixture: String,
    /// Script seed before resolving the inactive-boundary zero sentinel.
    pub requested_seed: u32,
    pub seed: u32,
    pub step_count: u64,
    pub steps: Vec<Action>,
    #[serde(serialize_with = "serialize_optional_scene")]
    pub start_scene: Option<AutomationScene>,
    pub max_input_ticks: u64,
    pub max_presentations: u64,
    pub max_wallclock_seconds: u64,
    pub max_startup_seconds: u64,
    pub max_idle_seconds: u64,
}

impl ResolvedScenario {
    /// Validate the resolved metadata against the same contract used at startup.
    pub fn validate(&self) -> Result<(), AutomationError> {
        let path = "resolved-scenario.json";
        if self.schema != RESOLVED_SCENARIO_SCHEMA
            || self.scenario_version != CURRENT_SCHEMA_VERSION
            || self.step_count != self.steps.len() as u64
        {
            return Err(AutomationError::InvalidValue {
                path: path.into(),
                field: "scenario",
                reason: "resolved schema, version or step count is inconsistent".into(),
            });
        }
        let validated = validate_script(
            RootDocument {
                version: self.scenario_version,
                name: self.name.clone(),
                start_scene: self.start_scene,
                budgets: Budgets {
                    max_input_ticks: self.max_input_ticks,
                    max_presentations: self.max_presentations,
                    max_wallclock_seconds: self.max_wallclock_seconds,
                    max_startup_seconds: Some(self.max_startup_seconds),
                    max_idle_seconds: Some(self.max_idle_seconds),
                },
                steps: self.steps.clone(),
                seed: Some(u64::from(self.requested_seed)),
                fixture: Some(self.fixture.clone()),
                start_save: None,
                native_obligation: None,
            },
            path,
        )?;
        if validated.seed() != self.seed {
            return Err(AutomationError::InvalidValue {
                path: path.into(),
                field: "seed",
                reason: "applied seed differs from the resolved RNG initialization argument".into(),
            });
        }
        Ok(())
    }

    /// SHA-256 of the versioned JSON serialization of all resolved inputs.
    /// Serialization is fallible and must never substitute an empty digest.
    pub fn replay_identity(&self) -> Result<String, AutomationError> {
        self.validate()?;
        let material = serde_json::to_vec(self).map_err(|error| AutomationError::InvalidJson {
            path: "resolved-scenario.json".into(),
            reason: error.to_string(),
        })?;
        Ok(crate::automation::identity::digest_hex(
            &crate::automation::identity::sha256_bytes(&material),
        ))
    }
}
