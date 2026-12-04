//! Action identities and committed-presentation obligations for native autoplay.

use super::script::{Action, ValidatedScript};
use super::trace::{RecordKind, TraceRecord};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The action family whose successful completion requires an OS checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointClass {
    Capture,
    Assertion,
    SemanticWait,
    Navigation,
}

pub use super::native_predicate::checkpoint_class;

/// An immutable obligation derived from the selected script, not from child output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeCheckpoint {
    pub action_index: usize,
    pub class: CheckpointClass,
    pub action: Action,
    pub id: String,
    pub parity_label: Option<String>,
}

/// Complete selected source identity and ordered checkpoint obligations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeCheckpointPlan {
    pub source_sha256: String,
    pub resolved_sha256: String,
    pub checkpoints: Vec<NativeCheckpoint>,
    pub linked_floors: bool,
    /// The script declares `expect_quit`: the game exits before an OS
    /// checkpoint is possible, so the trace must carry the game's own quit proof.
    pub expects_quit: bool,
}

impl NativeCheckpointPlan {
    /// Bind both exact source bytes and the complete resolved behavior, including seed.
    pub fn derive(source: &[u8], script: &ValidatedScript) -> Result<Self, String> {
        let resolved = serde_json::to_vec(&script.resolved()).map_err(|error| error.to_string())?;
        let resolved_sha256 = format!("{:x}", Sha256::digest(resolved));
        let mut checkpoints = Vec::new();
        for (index, action) in script.steps().iter().enumerate() {
            if let Some(class) = checkpoint_class(action)? {
                let id = checkpoint_id(&resolved_sha256, index);
                let parity_label = super::native_predicate::parity_label(action, &id, script)?;
                checkpoints.push(NativeCheckpoint {
                    action_index: index,
                    class,
                    action: action.clone(),
                    id,
                    parity_label,
                });
            }
        }
        Ok(Self {
            source_sha256: format!("{:x}", Sha256::digest(source)),
            resolved_sha256,
            checkpoints,
            // This additional proof is an explicit existing scenario obligation.
            // General actions never inherit its battle or presentation floors.
            linked_floors: matches!(
                script.native_obligation,
                Some(super::script::NativeObligation::LinkedPlayable)
            ),
            expects_quit: script
                .steps()
                .iter()
                .any(|action| matches!(action, Action::ExpectQuit(_))),
        })
    }

    pub(super) fn checkpoints_between(
        &self,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = &NativeCheckpoint> {
        self.checkpoints
            .iter()
            .filter(move |checkpoint| range.contains(&checkpoint.action_index))
    }

    /// The previous script capture, excluding intervening semantic checkpoints.
    pub fn previous_capture_for_change(
        &self,
        action_index: usize,
    ) -> Result<Option<usize>, String> {
        let position = self
            .checkpoints
            .iter()
            .position(|item| item.action_index == action_index)
            .ok_or("capture action is outside the selected checkpoint plan")?;
        if !matches!(&self.checkpoints[position].action, Action::Capture(step) if step.expect_change)
        {
            return Ok(None);
        }
        self.checkpoints[..position]
            .iter()
            .rev()
            .find(|item| matches!(item.action, Action::Capture(_)))
            .map(|item| Some(item.action_index))
            .ok_or_else(|| "expect_change has no previous script capture".to_string())
    }

    /// Return obligations newly committed in this exact trace prefix. Unknown,
    /// duplicated or reordered markers fail before any acknowledgement is sent.
    pub fn committed<'a>(
        &'a self,
        records: &[TraceRecord],
    ) -> Result<Vec<&'a NativeCheckpoint>, String> {
        let mut scan = CheckpointScan::default();
        scan.advance(self, records)?;
        Ok(self.checkpoints[..scan.committed()].iter().collect())
    }
}

/// Resumable form of [`NativeCheckpointPlan::committed`].
///
/// Each checkpoint marker is judged by the records between it and the previous
/// marker, and by the last presentation before it. Once a marker has passed, no
/// later record can change that verdict, so a growing trace is checked by
/// continuing from the first record not yet examined.
#[derive(Debug, Clone, Default)]
pub(crate) struct CheckpointScan {
    /// Records whose sequence, schema and run identity have been checked.
    identified: usize,
    /// Records already classified as marker, presentation or neither.
    classified: usize,
    committed: usize,
    marker_positions: Vec<usize>,
    previous_marker: usize,
    previous_presentation: u64,
    last_presentation: Option<usize>,
    history: super::native_predicate::PredicateHistory,
    /// Records examined over the scan's lifetime, kept across restarts.
    #[cfg(test)]
    visits: u64,
}

impl CheckpointScan {
    /// Forget all progress, for a trace whose earlier records changed or a
    /// shorter prefix than the one already scanned.
    pub(crate) fn restart(&mut self) {
        *self = Self {
            #[cfg(test)]
            visits: self.visits,
            ..Self::default()
        };
    }

    #[cfg(all(test, unix, feature = "debug-process"))]
    pub(crate) const fn visits(&self) -> u64 {
        self.visits
    }

    /// Number of selected obligations committed in the scanned prefix.
    pub(crate) const fn committed(&self) -> usize {
        self.committed
    }

    /// Positions of the committed markers, in trace order. Only the
    /// controller's trace cursor reads them.
    #[cfg(all(unix, feature = "debug-process"))]
    pub(crate) fn marker_positions(&self) -> &[usize] {
        &self.marker_positions
    }

    /// Check the records of `records` not yet examined. `records` must be the
    /// whole current prefix, extending the one scanned earlier. A failure
    /// leaves the scan at the failing marker so the same prefix fails again.
    pub(crate) fn advance(
        &mut self,
        plan: &NativeCheckpointPlan,
        records: &[TraceRecord],
    ) -> Result<(), String> {
        if self.identified > records.len() {
            self.restart();
        }
        self.check_identities(records)?;
        while let Some(record) = records.get(self.classified) {
            #[cfg(test)]
            {
                self.visits += 1;
            }
            match record.kind {
                RecordKind::Checkpoint => self.commit(plan, records, self.classified)?,
                RecordKind::Presentation => self.last_presentation = Some(self.classified),
                _ => {}
            }
            self.classified += 1;
        }
        Ok(())
    }

    fn check_identities(&mut self, records: &[TraceRecord]) -> Result<(), String> {
        let Some(first) = records.first() else {
            return Ok(());
        };
        for (index, record) in records.iter().enumerate().skip(self.identified) {
            if record.sequence != index as u64
                || !record.has_valid_schema()
                || first.run != record.run
            {
                return Err("native trace sequence, schema or run identity differs".into());
            }
            self.identified = index + 1;
        }
        Ok(())
    }

    fn commit(
        &mut self,
        plan: &NativeCheckpointPlan,
        records: &[TraceRecord],
        position: usize,
    ) -> Result<(), String> {
        let record = &records[position];
        let Some(evidence) = &record.checkpoint else {
            return Err("native checkpoint has no typed identity".into());
        };
        let expected = plan
            .checkpoints
            .get(self.committed)
            .ok_or("native checkpoint exceeds selected obligations")?;
        if evidence.id != expected.id || record.presentation.is_none() {
            return Err("native checkpoint action identity or committed frame differs".into());
        }
        let frame = record
            .presentation
            .as_ref()
            .ok_or("native checkpoint lacks frame")?;
        let present_position = self
            .last_presentation
            .ok_or("native checkpoint has no committed presentation")?;
        let presented = &records[present_position];
        if frame.count <= self.previous_presentation
            || frame.width == 0
            || frame.height == 0
            || present_position < self.previous_marker
            || presented.presentation.as_ref() != Some(frame)
        {
            return Err(
                "native checkpoint reused or misidentified a committed presentation".into(),
            );
        }
        let evidence_range = if expected.class == CheckpointClass::Capture
            || matches!(expected.action, Action::WaitForMainMenuReady(_))
        {
            present_position + 1..position
        } else {
            self.previous_marker..present_position
        };
        #[cfg(test)]
        {
            self.visits += evidence_range.len() as u64;
        }
        if !self
            .history
            .verify_checkpoint(expected, &records[evidence_range], frame)
        {
            return Err(
                "native checkpoint lacks its action's successful semantic/frame evidence".into(),
            );
        }
        self.previous_presentation = frame.count;
        self.previous_marker = position + 1;
        self.marker_positions.push(position);
        self.committed += 1;
        Ok(())
    }
}

/// Stable identity shared by the scheduler barrier and the external controller.
#[must_use]
pub fn checkpoint_id(resolved_sha256: &str, index: usize) -> String {
    format!("native:{resolved_sha256}:{index}")
}

/// Bind every selected obligation to its first committed publication and OS image.
#[cfg(feature = "debug-process")]
pub fn validate_correlations(
    manifest: &super::native_window::NativeAcceptanceManifest,
    records: &[TraceRecord],
) -> Result<(), String> {
    use super::native_window::NativeScreenshotStage;
    let plan = manifest
        .window
        .checkpoint_plan
        .as_ref()
        .ok_or("native checkpoint plan is missing")?;
    if plan.expects_quit
        && !records.iter().any(|record| {
            record.kind == RecordKind::SemanticAssertion
                && record.label.as_deref() == Some(super::coordinator::QUIT_VERIFIED_LABEL)
        })
    {
        return Err("script declares expect_quit but the trace has no quit_verified record".into());
    }
    let committed = plan.committed(records)?;
    if committed.len() != plan.checkpoints.len() {
        return Err("native run omitted selected checkpoint obligations".into());
    }
    let markers = records
        .iter()
        .filter(|record| record.kind == RecordKind::Checkpoint);
    for (obligation, marker) in committed.iter().zip(markers) {
        let first = manifest
            .publications
            .iter()
            .find(|publication| publication.state.semantic.trace_record_count > marker.sequence)
            .ok_or("checkpoint has no acknowledged publication")?;
        let stage = NativeScreenshotStage::Checkpoint {
            action_index: obligation.action_index,
        };
        let shots: Vec<_> = manifest
            .window
            .screenshots
            .iter()
            .filter(|shot| shot.stage == stage)
            .collect();
        if shots.len() != 1
            || shots[0].committed_presentation != first.state.committed_presentation
            || marker.presentation.as_ref().map(|frame| frame.count)
                != Some(shots[0].committed_presentation)
            || shots[0].trace_record_count != first.state.semantic.trace_record_count
        {
            return Err(
                "checkpoint image does not bind the first committed action publication".into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(actions: serde_json::Value) -> (Vec<u8>, ValidatedScript) {
        let source = serde_json::to_vec(&serde_json::json!({
            "version": 1, "name": "checkpoint-test", "budgets": {
                "max_input_ticks": 1000, "max_presentations": 1000, "max_wallclock_seconds": 60
            }, "steps": actions
        }))
        .unwrap();
        let doc = super::super::script::parse_script(&source, "test.json").unwrap();
        let script = super::super::script::validate_script(doc, "test.json").unwrap();
        (source, script)
    }

    fn record(kind: RecordKind, label: &str, sequence: u64) -> TraceRecord {
        let mut record = super::super::capture::capture_trace_record(
            sequence,
            0,
            super::super::scheduler::CaptureGeneration(9),
            label,
        );
        record.kind = kind;
        record.label = Some(label.into());
        record
    }

    fn committed_trace(plan: &NativeCheckpointPlan, label: &str) -> Vec<TraceRecord> {
        let frame = super::super::trace::PresentationEvidence {
            count: 7,
            generation: 9,
            width: 320,
            height: 240,
        };
        let obligation = &plan.checkpoints[0];
        let mut evidence = record(RecordKind::SemanticAssertion, label, 0);
        if let Action::Capture(step) = &obligation.action {
            evidence.kind = RecordKind::Capture;
            evidence.label = Some(format!("{}_gen9", step.label));
            evidence.presentation = Some(frame.clone());
        }
        let mut present = record(RecordKind::Presentation, "", 1);
        present.presentation = Some(frame.clone());
        let mut checkpoint = record(RecordKind::Checkpoint, "", 2);
        checkpoint.presentation = Some(frame);
        checkpoint.checkpoint = Some(super::super::trace::CheckpointEvidence {
            id: obligation.id.clone(),
        });
        if obligation.class == CheckpointClass::Capture {
            present.sequence = 0;
            evidence.sequence = 1;
            vec![present, evidence, checkpoint]
        } else {
            vec![evidence, present, checkpoint]
        }
    }

    #[test]
    fn native_battle_schema_is_accepted_by_incremental_checkpoint_scan() {
        let (source, script) = script(serde_json::json!([{"action":"finish"}]));
        let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
        let mut battle = record(RecordKind::NativeBattle, "", 0);
        battle.schema = TraceRecord::NATIVE_SCHEMA;
        let mut scan = CheckpointScan::default();
        scan.advance(&plan, &[battle.clone()]).unwrap();
        assert!(plan.committed(&[battle.clone()]).unwrap().is_empty());
        battle.schema = TraceRecord::SCHEMA;
        assert!(CheckpointScan::default().advance(&plan, &[battle]).is_err());
        let mut capture = record(RecordKind::Capture, "", 0);
        capture.schema = TraceRecord::NATIVE_SCHEMA;
        assert!(CheckpointScan::default()
            .advance(&plan, &[capture])
            .is_err());
    }

    #[test]
    fn parity_checkpoints_bind_requests_seed_fixture_and_action_identity() {
        for action in [
            serde_json::json!({"action":"configure_parity_melee","ships":[[7,8,9,10,11,12,13],[7,8,9,10,11,12,13]],"cyborg":true}),
            serde_json::json!({"action":"run_parity_fixture","fixture":"mixed-collision"}),
            serde_json::json!({"action":"run_parity_corpus","fleet":1}),
        ] {
            let (source, script) = script(serde_json::json!([action, action, {"action":"finish"}]));
            let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
            let proof = serde_json::json!({
                "checkpoint": plan.checkpoints[0].id,
                "seed": script.seed(),
                "requested_seed": script.seed,
                "roster": match &plan.checkpoints[0].action {
                    Action::ConfigureParityMelee(request) => serde_json::json!(request.ships),
                    Action::RunParityFixture(request) => serde_json::json!(request.fixture.ships()),
                    Action::RunParityCorpus(request) => serde_json::json!(request.bouts().unwrap()),
                    _ => unreachable!(),
                },
                "fixture": script.fixture(),
                "request": plan.checkpoints[0].action,
            });
            let label = |proof: &serde_json::Value| format!("native_parity:{proof}");
            let trace = committed_trace(&plan, &label(&proof));
            assert_eq!(plan.committed(&trace).unwrap().len(), 1);
            for key in [
                "checkpoint",
                "seed",
                "requested_seed",
                "fixture",
                "request",
                "roster",
            ] {
                let mut missing = proof.clone();
                missing.as_object_mut().unwrap().remove(key);
                assert!(plan
                    .committed(&committed_trace(&plan, &label(&missing)))
                    .is_err());
                let mut wrong = proof.clone();
                wrong[key] = match key {
                    "seed" | "requested_seed" => serde_json::json!(script.seed() + 1),
                    "request" => serde_json::json!({"action":"run_parity_corpus","fleet":3}),
                    _ => serde_json::json!("another-request"),
                };
                assert!(plan
                    .committed(&committed_trace(&plan, &label(&wrong)))
                    .is_err());
            }
            for (key, wrong_value) in match &plan.checkpoints[0].action {
                Action::ConfigureParityMelee(_) => vec![
                    (
                        "ships",
                        serde_json::json!([[0, 8, 9, 10, 11, 12, 13], [7, 8, 9, 10, 11, 12, 13]]),
                    ),
                    ("cyborg", serde_json::json!(false)),
                ],
                Action::RunParityFixture(_) => vec![("fixture", serde_json::json!("pool-full"))],
                Action::RunParityCorpus(_) => vec![("fleet", serde_json::json!(2))],
                _ => unreachable!(),
            } {
                let mut wrong = proof.clone();
                wrong["request"][key] = wrong_value;
                assert!(plan
                    .committed(&committed_trace(&plan, &label(&wrong)))
                    .is_err());
                let mut missing = proof.clone();
                missing["request"].as_object_mut().unwrap().remove(key);
                assert!(plan
                    .committed(&committed_trace(&plan, &label(&missing)))
                    .is_err());
            }
            let mut wrong_kind = trace.clone();
            wrong_kind[0].kind = RecordKind::Failure;
            assert!(plan.committed(&wrong_kind).is_err());
            for bare in [
                "parity_melee_configured",
                "parity_fixture_started",
                "parity_corpus_completed:1",
            ] {
                assert!(plan.committed(&committed_trace(&plan, bare)).is_err());
            }
            // Even identical requests need their own successful execution.
            let mut stale = trace.clone();
            let mut second = trace;
            for record in &mut second {
                record.sequence += 3;
                if let Some(frame) = &mut record.presentation {
                    frame.count += 1;
                }
                if let Some(checkpoint) = &mut record.checkpoint {
                    checkpoint.id = plan.checkpoints[1].id.clone();
                }
            }
            stale.extend(second);
            assert!(plan.committed(&stale).is_err());
            let mut fresh = proof.clone();
            fresh["checkpoint"] = serde_json::json!(plan.checkpoints[1].id);
            stale[3].label = Some(label(&fresh));
            assert_eq!(plan.committed(&stale).unwrap().len(), 2);
        }
    }

    #[test]
    fn pkunk_committed_scan_keeps_death_across_capture_and_requires_live_restoration() {
        let (source, script) = script(serde_json::json!([
            {"action":"wait_for_pkunk_rebirth","side":0,"phase":"dead","max_ticks":100},
            {"action":"capture","label":"death"},
            {"action":"wait_for_pkunk_rebirth","side":0,"phase":"restored","max_ticks":100},
            {"action":"capture","label":"restored"},
            {"action":"finish"}
        ]));
        let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
        let mut trace = Vec::new();
        for (index, label) in [
            "pkunk_dead:side=0:slot=3:generation=7:alive_tick=10:death_tick=11:crew=0",
            "death_gen9",
            "pkunk_restored:side=0:slot=3:generation=7:alive_tick=10:death_tick=11:crew=8:restored_tick=12",
            "restored_gen9",
        ].into_iter().enumerate() {
            let obligation = &plan.checkpoints[index];
            if index % 2 == 0 {
                let samples = super::super::native_predicate::tests::pkunk_records(label, index == 2);
                trace.extend(samples);
            }
            let frame = super::super::trace::PresentationEvidence { count: index as u64 + 1, generation: 9, width: 320, height: 240 };
            let mut present = record(RecordKind::Presentation, "", 0);
            present.presentation = Some(frame.clone());
            trace.push(present);
            if index % 2 == 1 {
                let mut capture = record(RecordKind::Capture, label, 0);
                capture.presentation = Some(frame.clone());
                trace.push(capture);
            }
            let mut marker = record(RecordKind::Checkpoint, "", 0);
            marker.presentation = Some(frame.clone());
            marker.checkpoint = Some(super::super::trace::CheckpointEvidence {id: obligation.id.clone()});
            trace.push(marker);
        }
        for (sequence, record) in trace.iter_mut().enumerate() {
            record.sequence = sequence as u64;
        }
        assert_eq!(plan.committed(&trace).unwrap().len(), 4);
        let mut wrong = trace.clone();
        let restored = wrong
            .iter_mut()
            .find(|record| {
                record
                    .native_battle
                    .as_ref()
                    .is_some_and(|sample| sample.frame == 12)
            })
            .unwrap();
        restored
            .native_battle
            .as_mut()
            .unwrap()
            .tick
            .as_mut()
            .unwrap()
            .ships[0]
            .as_mut()
            .unwrap()
            .identity[1] += 1;
        assert!(plan.committed(&wrong).is_err());
        wrong = trace.clone();
        wrong.retain(|record| record.kind != RecordKind::NativeBattle);
        for (sequence, record) in wrong.iter_mut().enumerate() {
            record.sequence = sequence as u64;
        }
        assert!(plan.committed(&wrong).is_err());
    }

    #[test]
    fn pkunk_death_and_restoration_are_distinct_native_obligations() {
        let (source, script) = script(serde_json::json!([
            {"action":"wait_for_pkunk_rebirth","side":0,"phase":"dead","max_ticks":100},
            {"action":"capture","label":"pkunk-dead"},
            {"action":"wait_for_pkunk_rebirth","side":0,"phase":"restored","max_ticks":100},
            {"action":"capture","label":"pkunk-restored"},
            {"action":"finish"}
        ]));
        let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
        assert_eq!(plan.checkpoints.len(), 4);
        assert_eq!(plan.checkpoints[0].class, CheckpointClass::SemanticWait);
        assert_eq!(plan.checkpoints[2].class, CheckpointClass::SemanticWait);
        assert_ne!(plan.checkpoints[0].id, plan.checkpoints[2].id);
    }

    #[test]
    fn unsupported_predicates_are_rejected_during_plan_construction() {
        let (source, script) = script(serde_json::json!([
            {"action":"assert_parity_fixture"}, {"action":"finish"}
        ]));
        let error = NativeCheckpointPlan::derive(&source, &script).unwrap_err();
        assert!(error.contains("native proof is unsupported"), "{error}");
    }

    #[test]
    fn fighting_a_battle_is_navigation() {
        for action in ["fight_battle", "fight_encounter"] {
            let fight = serde_json::json!({"action":action,"max_ticks":600});
            let (source, script) = script(serde_json::json!([fight, {"action":"finish"}]));
            let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
            let classes: Vec<_> = plan.checkpoints.iter().map(|item| item.class).collect();
            assert_eq!(classes, vec![CheckpointClass::Navigation]);
        }
    }

    #[test]
    fn mineral_collection_is_navigation_and_the_element_assertion_is_an_assertion() {
        let collect = serde_json::json!({
            "action":"collect_planet_minerals","category":"radioactive",
            "minimum_units":1,"max_ticks":600
        });
        let element = serde_json::json!({
            "action":"assert_ship_element","category":"radioactive","minimum":1
        });
        let (source, script) = script(serde_json::json!([collect, element, {"action":"finish"}]));
        let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
        let classes: Vec<_> = plan.checkpoints.iter().map(|item| item.class).collect();
        assert_eq!(
            classes,
            vec![CheckpointClass::Navigation, CheckpointClass::Assertion]
        );
    }

    #[test]
    fn native_checkpoints_reject_reused_commits_and_post_present_assertions() {
        let (source, script) = script(serde_json::json!([
            {"action":"assert_battle_frames","minimum":4},
            {"action":"assert_battle_frames","minimum":4},
            {"action":"finish"}
        ]));
        let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
        let mut trace = committed_trace(&plan, "battle_frames_verified:count=4");
        assert!(plan.committed(&trace).is_ok());
        let mut second = trace[2].clone();
        second.sequence = 4;
        second.checkpoint.as_mut().unwrap().id = plan.checkpoints[1].id.clone();
        trace.push(record(
            RecordKind::SemanticAssertion,
            "battle_frames_verified:count=4",
            3,
        ));
        trace.push(second);
        assert!(
            plan.committed(&trace).is_err(),
            "two obligations reused one committed frame"
        );
        let mut trace = committed_trace(&plan, "battle_frames_verified:count=4");
        trace.swap(0, 1);
        for (index, record) in trace.iter_mut().enumerate() {
            record.sequence = index as u64;
        }
        assert!(
            plan.committed(&trace).is_err(),
            "assertion happened after its purported commit"
        );
    }

    #[test]
    fn expect_quit_needs_no_os_checkpoint_but_binds_the_trace_proof() {
        let (source, quit) = script(serde_json::json!([
            {"action": "tap_menu_key", "key": "select", "value": 1, "hold": 1, "settle": 1},
            {"action": "expect_quit"},
            {"action": "finish"}
        ]));
        let plan = NativeCheckpointPlan::derive(&source, &quit).unwrap();
        assert!(plan.expects_quit);
        assert!(
            plan.checkpoints.is_empty(),
            "the game exits before any capture"
        );
        let (source, other) = script(serde_json::json!([{"action": "finish"}]));
        assert!(
            !NativeCheckpointPlan::derive(&source, &other)
                .unwrap()
                .expects_quit
        );
    }

    #[test]
    fn checkpoint_classes_require_successful_predicates_at_the_committed_frame() {
        for (action, label, class) in [
            (
                serde_json::json!({"action":"capture", "label":"menu"}),
                "",
                CheckpointClass::Capture,
            ),
            (
                serde_json::json!({"action":"assert_battle_frames", "minimum":30}),
                "battle_frames_verified:count=30",
                CheckpointClass::Assertion,
            ),
            (
                serde_json::json!({"action":"wait_for_battle_frames", "minimum":30, "max_ticks":40}),
                "battle_frames_reached:count=30:minimum=30",
                CheckpointClass::SemanticWait,
            ),
            (
                serde_json::json!({"action":"navigate_to_planet", "planet":2, "max_ticks":40}),
                "navigation_reached:planet=2",
                CheckpointClass::Navigation,
            ),
        ] {
            let (source, script) = script(serde_json::json!([action, {"action":"finish"}]));
            let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
            assert_eq!(plan.checkpoints[0].class, class);
            assert!(!plan.linked_floors);
            let trace = committed_trace(&plan, label);
            assert_eq!(plan.committed(&trace).unwrap().len(), 1);
            let mut changed = trace.clone();
            let evidence_index = usize::from(class == CheckpointClass::Capture);
            changed[evidence_index].label = Some("unrelated".into());
            assert!(plan.committed(&changed).is_err());
            let mut changed = trace.clone();
            changed.swap(0, 1);
            for (index, record) in changed.iter_mut().enumerate() {
                record.sequence = index as u64;
            }
            assert!(plan.committed(&changed).is_err());
            let mut changed = trace.clone();
            changed[2].presentation.as_mut().unwrap().count += 1;
            assert!(plan.committed(&changed).is_err());
            let mut changed = trace.clone();
            changed[2].checkpoint.as_mut().unwrap().id.push('0');
            assert!(plan.committed(&changed).is_err());
            let mut duplicate = trace.clone();
            duplicate.push(trace[2].clone());
            assert!(plan.committed(&duplicate).is_err());
        }
    }

    #[test]
    fn checkpoint_identity_binds_source_seed_and_action_order() {
        let (source, script) = script(serde_json::json!([
            {"action":"capture", "label":"one"}, {"action":"capture", "label":"two"}, {"action":"finish"}
        ]));
        let plan = NativeCheckpointPlan::derive(&source, &script).unwrap();
        let mut whitespace = source.clone();
        whitespace.push(b' ');
        let reformatted = NativeCheckpointPlan::derive(&whitespace, &script).unwrap();
        assert_ne!(plan.source_sha256, reformatted.source_sha256);
        assert_eq!(plan.checkpoints, reformatted.checkpoints);
        let mut seeded = script.clone();
        seeded.seed += 1;
        assert_ne!(
            plan.checkpoints[0].id,
            NativeCheckpointPlan::derive(&source, &seeded)
                .unwrap()
                .checkpoints[0]
                .id
        );
        let mut reordered = script.clone();
        reordered.steps.swap(0, 1);
        assert_ne!(
            plan.checkpoints,
            NativeCheckpointPlan::derive(&source, &reordered)
                .unwrap()
                .checkpoints
        );
        let mut trace = committed_trace(&plan, "");
        trace[2].checkpoint.as_mut().unwrap().id = plan.checkpoints[1].id.clone();
        assert!(plan.committed(&trace).is_err());
    }

    #[test]
    fn every_existing_capture_and_semantic_family_is_derived_without_rewriting_scripts() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
        let mut classes = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let source = std::fs::read(&path).unwrap();
            let document = super::super::script::parse_script(&source, &path).unwrap();
            let script = super::super::script::validate_script(document, &path).unwrap();
            let derived = NativeCheckpointPlan::derive(&source, &script);
            if script.steps().iter().any(|action| {
                matches!(
                    action,
                    Action::ConnectNetplay(_) | Action::AssertParityFixture
                )
            }) {
                assert!(derived.unwrap_err().contains("native proof is unsupported"));
                continue;
            }
            let plan = derived.unwrap();
            let expected_captures = script
                .steps()
                .iter()
                .filter(|action| matches!(action, Action::Capture(_)))
                .count();
            assert_eq!(
                plan.checkpoints
                    .iter()
                    .filter(|item| item.class == CheckpointClass::Capture)
                    .count(),
                expected_captures,
                "{}",
                path.display()
            );
            for item in &plan.checkpoints {
                assert_eq!(&item.action, &script.steps()[item.action_index]);
                classes.insert(format!("{:?}", item.class));
            }
        }
        assert_eq!(classes.len(), 4);
    }
}
