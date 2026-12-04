//! Typed JSONL trace records and the ordered commit synchronization primitive.
//!
//! Implements REQ-TRACE-001 (serialization primitive) and REQ-IO-001 (ordered
//! reservation/commit). The ordered commit object waits synchronously for
//! `sequence == next_to_publish`, writes exactly that record, advances the
//! cursor, and notifies waiters. It never holds the runtime mutex while
//! waiting or writing.
//!
//! @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
//! @requirement REQ-IO-001, REQ-TRACE-001

use crate::automation::error::AutomationError;
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::Arc;

// ===========================================================================
//  Typed JSONL records (REQ-TRACE-001)
// ===========================================================================

/// The kind of trace record.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
/// @requirement REQ-TRACE-001
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    RunStart,
    RunEnd,
    InputTick,
    NativeBattle,
    NativeGraphics,
    Presentation,
    Capture,
    MenuTransition,
    SemanticAssertion,
    SeedApplication,
    Readiness,
    CommandAcknowledgement,
    Checkpoint,
    Failure,
    Terminal,
}

/// Stable automation seed domains. Each application is recorded at the exact
/// initialization boundary that consumes the seed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SeedDomain {
    SuperMeleeMenu,
    SuperMeleeBattle,
    /// The generator seeding that happens when a new game starts.
    ///
    /// Without this the campaign seeds itself from the wall clock, so nothing
    /// outside Super Melee replays: two runs of the same script at the same
    /// commit produce different planet surfaces.
    NewGame,
    /// Campaign combat and hyperspace reseed at each Battle entry.
    CampaignBattle,
}

impl SeedDomain {
    pub const SUPER_MELEE_MENU_ID: u32 = 1;
    pub const SUPER_MELEE_BATTLE_ID: u32 = 2;
    pub const NEW_GAME_ID: u32 = 3;
    pub const CAMPAIGN_BATTLE_ID: u32 = 4;

    #[must_use]
    pub fn from_ffi(value: u32) -> Option<Self> {
        match value {
            Self::SUPER_MELEE_MENU_ID => Some(Self::SuperMeleeMenu),
            Self::SUPER_MELEE_BATTLE_ID => Some(Self::SuperMeleeBattle),
            Self::NEW_GAME_ID => Some(Self::NewGame),
            Self::CAMPAIGN_BATTLE_ID => Some(Self::CampaignBattle),
            _ => None,
        }
    }
}

/// Typed seed application evidence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SeedApplication {
    pub domain: SeedDomain,
    pub seed: u32,
}

/// Metadata for the immutable frame read back immediately before presentation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PresentationEvidence {
    pub count: u64,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
}

/// Typed activity assertion evidence from the live activity word.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActivityEvidence {
    pub word: u16,
    pub mask: u16,
    pub equals: u16,
    pub passed: bool,
}

/// Typed readiness evidence: what became ready, and the observation that
/// proved it ready.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReadinessEvidence {
    pub subject: String,
    pub observation: String,
}

/// The outcome of an authenticated transport command.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AckOutcome {
    Accepted,
    RejectedBadNonce,
    RejectedReplay,
    RejectedUnknownCommand,
    RejectedPushFailed,
}

/// Typed command-acknowledgement evidence.
///
/// Carries the command identity, the packet nonce, and the acknowledgement
/// outcome, so a lost or rejected acknowledgement stays visible in retained
/// evidence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CommandAcknowledgement {
    pub command: String,
    pub nonce: String,
    pub outcome: AckOutcome,
}

/// Typed checkpoint evidence with a stable checkpoint id.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointEvidence {
    pub id: String,
}

/// Typed non-terminal failure evidence.
///
/// A failure record reports a fault the run survived; the run still ends
/// with exactly one terminal record, so the two must stay distinguishable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FailureEvidence {
    pub classification: String,
    pub detail: String,
}

/// Compact native-only input/frame samples and exact replacement-gate reads.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NativeBattleEvidence {
    pub frame: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick: Option<uqm_engine::observe::battle::BattleTick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<uqm_engine::observe::battle::ReplacementGate>,
    pub picker_active: bool,
    pub picker_generation: u64,
    pub delta_ms: Option<u64>,
}

/// A typed JSONL trace record. Each record is independently serializable as
/// one JSON object on one line.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
/// @requirement REQ-TRACE-001
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TraceRecord {
    pub schema: u16,
    pub run: u64,
    pub sequence: u64,
    pub input_seen: u64,
    pub present_seen: u64,
    pub elapsed_ms: u64,
    pub kind: RecordKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_application: Option<SeedApplication>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<PresentationEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<ActivityEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness: Option<ReadinessEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_acknowledgement: Option<CommandAcknowledgement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_battle: Option<NativeBattleEvidence>,
}

impl TraceRecord {
    /// Current schema version. Version 2 added the readiness, command
    /// acknowledgement, checkpoint, and failure records to the version 1 set.
    pub const SCHEMA: u16 = 2;
    /// Schema 3 adds native-only diagnostics; replay records remain schema 2.
    pub const NATIVE_SCHEMA: u16 = 3;

    pub(super) fn header(
        kind: RecordKind,
        input_seen: u64,
        present_seen: u64,
        elapsed_ms: u64,
    ) -> Self {
        let schema = if matches!(kind, RecordKind::NativeBattle | RecordKind::NativeGraphics) {
            Self::NATIVE_SCHEMA
        } else {
            Self::SCHEMA
        };
        Self {
            schema,
            run: 1,
            sequence: 0,
            input_seen,
            present_seen,
            elapsed_ms,
            kind,
            label: None,
            from: None,
            to: None,
            terminal_reason: None,
            seed_application: None,
            presentation: None,
            activity: None,
            readiness: None,
            command_acknowledgement: None,
            checkpoint: None,
            failure: None,
            native_battle: None,
        }
    }

    /// Native-only diagnostic records use schema 3; other kinds retain schema 2.
    #[must_use]
    pub fn has_valid_schema(&self) -> bool {
        self.schema
            == if matches!(
                self.kind,
                RecordKind::NativeBattle | RecordKind::NativeGraphics
            ) {
                Self::NATIVE_SCHEMA
            } else {
                Self::SCHEMA
            }
    }

    /// Serialize this record as one JSON line followed by a newline.
    ///
    /// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
    /// @requirement REQ-TRACE-001
    pub fn to_jsonl(&self) -> Result<String, AutomationError> {
        serde_json::to_string(self)
            .map(|s| format!("{s}\n"))
            .map_err(|e| AutomationError::InvalidJson {
                path: "<trace>".into(),
                reason: e.to_string(),
            })
    }

    /// Parse one JSONL line into a trace record.
    ///
    /// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
    /// @requirement REQ-TRACE-001
    pub fn from_jsonl(line: &str) -> Result<Self, AutomationError> {
        serde_json::from_str(line.trim()).map_err(|e| AutomationError::InvalidJson {
            path: "<trace>".into(),
            reason: e.to_string(),
        })
    }
}

// ===========================================================================
//  OrderedCommit synchronization primitive (REQ-IO-001)
// ===========================================================================

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct TraceFailure(#[source] Arc<io::Error>);

/// Internal state of the ordered commit object.
#[derive(Debug)]
struct OrderedCommitState {
    /// The next sequence number to publish.
    next_to_publish: u64,
    /// The next sequence number to allocate via reserve().
    next_to_reserve: u64,
    /// Submitted records keyed by sequence number.
    pending: BTreeMap<u64, SubmitEntry>,
    /// The first append or publication failure, retained for every later caller.
    failure: Option<Arc<io::Error>>,
}

/// An entry submitted to the ordered commit object.
#[derive(Debug)]
enum SubmitEntry {
    /// A record waiting to be published.
    Record(String),
    /// A cancelled slot (advance cursor without writing).
    Cancelled,
}

/// RAII reservation guard. On drop, publishes either success (if committed)
/// or cancellation. This ensures a missing sequence can never block later
/// commits.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
/// @requirement REQ-IO-001
pub struct Reservation {
    sequence: u64,
    committed: Option<String>,
    commit: Arc<OrderedCommitInner>,
}

impl Reservation {
    /// The sequence number held by this reservation.
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Serialize one record with this reservation's sequence. Failure cancels
    /// the slot and remains fatal to the run's publication and finalization.
    pub fn append(mut self, mut record: TraceRecord) -> io::Result<()> {
        record.sequence = self.sequence;
        let inner = &self.commit;
        inner.check_failure()?;
        let jsonl = record
            .to_jsonl()
            .map_err(|error| inner.fail(io::Error::other(error)))?;
        self.committed = Some(jsonl);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn commit_raw(mut self, jsonl: String) {
        self.committed = Some(jsonl);
    }

    /// Explicitly cancel this reservation.
    pub fn cancel(mut self) {
        self.committed = None;
        // Drop will publish cancellation.
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let entry = match self.committed.take() {
            Some(jsonl) => SubmitEntry::Record(jsonl),
            None => SubmitEntry::Cancelled,
        };
        self.commit.submit(self.sequence, entry);
    }
}

/// Inner shared state behind the ordered commit object.
#[derive(Debug)]
struct OrderedCommitInner {
    state: Mutex<OrderedCommitState>,
    cv: Condvar,
}

impl OrderedCommitInner {
    fn submit(&self, sequence: u64, entry: SubmitEntry) {
        let mut state = self.state.lock();
        state.pending.insert(sequence, entry);
        self.cv.notify_all();
    }

    fn run_publisher(&self, sink: &mut dyn Write) -> io::Result<()> {
        loop {
            let (sequence, entry) = {
                let mut state = self.state.lock();
                loop {
                    Self::state_result(&state)?;
                    let next = state.next_to_publish;
                    if let Some(entry) = state.pending.remove(&next) {
                        break (next, entry);
                    }
                    if state.pending.is_empty() {
                        return Ok(());
                    }
                    self.cv.wait(&mut state);
                }
            };

            if let SubmitEntry::Record(jsonl) = &entry {
                if let Err(error) = sink.write_all(jsonl.as_bytes()).and_then(|()| sink.flush()) {
                    let error = self.fail(error);
                    self.state.lock().pending.insert(sequence, entry);
                    return Err(error);
                }
            }

            let mut state = self.state.lock();
            // Reservations reject MAX, so every admitted slot has a successor.
            state.next_to_publish = sequence + 1;
            self.cv.notify_all();
        }
    }

    fn state_result(state: &OrderedCommitState) -> io::Result<()> {
        match &state.failure {
            Some(error) => Err(io::Error::new(
                error.kind(),
                TraceFailure(Arc::clone(error)),
            )),
            None => Ok(()),
        }
    }

    fn check_failure(&self) -> io::Result<()> {
        Self::state_result(&self.state.lock())
    }

    fn fail(&self, error: io::Error) -> io::Error {
        let mut state = self.state.lock();
        let error = state.failure.get_or_insert_with(|| Arc::new(error));
        self.cv.notify_all();
        io::Error::new(error.kind(), TraceFailure(Arc::clone(error)))
    }

    fn reserve_next_sequence(&self) -> io::Result<u64> {
        let mut state = self.state.lock();
        Self::state_result(&state)?;
        let sequence = state.next_to_reserve;
        let Some(next) = sequence.checked_add(1) else {
            let error = Arc::new(io::Error::other("trace sequence exhausted"));
            state.failure = Some(Arc::clone(&error));
            self.cv.notify_all();
            return Err(io::Error::new(error.kind(), TraceFailure(error)));
        };
        state.next_to_reserve = next;
        Ok(sequence)
    }

    fn next_sequence(&self) -> u64 {
        self.state.lock().next_to_reserve
    }
}

/// The ordered commit object. Manages sequence reservation, publication, and
/// RAII cancellation.
///
/// Cloning shares the same publication state, so a clone is another handle
/// on the one ordered publish path rather than a second sink.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
/// @requirement REQ-IO-001
#[derive(Debug, Clone)]
pub struct OrderedCommit {
    inner: Arc<OrderedCommitInner>,
}

impl OrderedCommit {
    /// Create a new ordered commit object starting at sequence 0.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(OrderedCommitInner {
                state: Mutex::new(OrderedCommitState {
                    next_to_publish: 0,
                    next_to_reserve: 0,
                    pending: BTreeMap::new(),
                    failure: None,
                }),
                cv: Condvar::new(),
            }),
        }
    }

    /// Reserve the next sequence number. Returns an RAII guard that publishes
    /// on commit or drop.
    pub fn reserve(&self) -> io::Result<Reservation> {
        let sequence = self.inner.reserve_next_sequence()?;
        Ok(Reservation {
            sequence,
            committed: None,
            commit: Arc::clone(&self.inner),
        })
    }

    /// Append a typed record through the run's single reservation/serialization path.
    pub fn append(&self, record: TraceRecord) -> io::Result<()> {
        self.reserve()?.append(record)
    }

    /// Publish all pending records in order to the given sink. Blocks until
    /// all currently-submitted records are written.
    ///
    /// @plan PLAN-20260723-RUNTIME-AUTOMATION.P03
    /// @requirement REQ-IO-001
    pub fn publish_all(&self, sink: &mut dyn Write) -> Result<(), std::io::Error> {
        self.inner.run_publisher(sink)
    }

    pub(super) fn fail(&self, error: io::Error) -> io::Error {
        self.inner.fail(error)
    }

    /// Whether append or publication has experienced a fatal error.
    #[must_use]
    pub fn has_failed(&self) -> bool {
        self.inner.state.lock().failure.is_some()
    }

    /// The next sequence number that would be reserved.
    #[must_use]
    pub fn next_sequence(&self) -> u64 {
        self.inner.next_sequence()
    }
}

impl Default for OrderedCommit {
    fn default() -> Self {
        Self::new()
    }
}

// ===========================================================================
//  Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // --- JSONL records ---

    #[test]
    fn record_roundtrip() {
        let rec = TraceRecord {
            schema: TraceRecord::SCHEMA,
            run: 1,
            sequence: 5,
            input_seen: 10,
            present_seen: 3,
            elapsed_ms: 1234,
            kind: RecordKind::InputTick,
            label: None,
            from: None,
            to: None,
            terminal_reason: None,
            seed_application: None,
            presentation: None,
            activity: None,
            readiness: None,
            command_acknowledgement: None,
            checkpoint: None,
            failure: None,
            native_battle: None,
        };
        let jsonl = rec.to_jsonl().unwrap();
        assert!(jsonl.ends_with('\n'));
        let parsed = TraceRecord::from_jsonl(&jsonl).unwrap();
        assert_eq!(parsed, rec);
    }

    #[test]
    fn record_with_semantic_transition() {
        let rec = TraceRecord {
            schema: TraceRecord::SCHEMA,
            run: 1,
            sequence: 0,
            input_seen: 0,
            present_seen: 0,
            elapsed_ms: 0,
            kind: RecordKind::SemanticAssertion,
            label: None,
            from: Some("NewGame".into()),
            to: Some("LoadGame".into()),
            terminal_reason: None,
            seed_application: None,
            presentation: None,
            activity: None,
            readiness: None,
            command_acknowledgement: None,
            checkpoint: None,
            failure: None,
            native_battle: None,
        };
        let jsonl = rec.to_jsonl().unwrap();
        assert!(jsonl.contains("NewGame"));
        assert!(jsonl.contains("LoadGame"));
        assert!(jsonl.contains("semantic_assertion"));
    }

    #[test]
    fn typed_runtime_evidence_roundtrips() {
        let records = [
            TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 0,
                input_seen: 0,
                present_seen: 0,
                elapsed_ms: 0,
                kind: RecordKind::SeedApplication,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: Some(SeedApplication {
                    domain: SeedDomain::SuperMeleeBattle,
                    seed: 0x55AA_2317,
                }),
                presentation: None,
                activity: None,
                readiness: None,
                command_acknowledgement: None,
                checkpoint: None,
                failure: None,
                native_battle: None,
            },
            TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 1,
                input_seen: 1,
                present_seen: 2,
                elapsed_ms: 3,
                kind: RecordKind::Presentation,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: Some(PresentationEvidence {
                    count: 2,
                    generation: 4,
                    width: 320,
                    height: 240,
                }),
                activity: None,
                readiness: None,
                command_acknowledgement: None,
                checkpoint: None,
                failure: None,
                native_battle: None,
            },
            TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 2,
                input_seen: 2,
                present_seen: 2,
                elapsed_ms: 4,
                kind: RecordKind::SemanticAssertion,
                label: Some("activity_assertion_passed".into()),
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: None,
                activity: Some(ActivityEvidence {
                    word: 0x0102,
                    mask: 0x00ff,
                    equals: 2,
                    passed: true,
                }),
                readiness: None,
                command_acknowledgement: None,
                checkpoint: None,
                failure: None,
                native_battle: None,
            },
        ];

        for record in records {
            let parsed = TraceRecord::from_jsonl(&record.to_jsonl().unwrap()).unwrap();
            assert_eq!(parsed, record);
        }
    }

    #[test]
    fn seed_domains_are_strict_and_repeated_applications_remain_distinct() {
        assert_eq!(SeedDomain::from_ffi(1), Some(SeedDomain::SuperMeleeMenu));
        assert_eq!(SeedDomain::from_ffi(2), Some(SeedDomain::SuperMeleeBattle));
        assert_eq!(SeedDomain::from_ffi(3), Some(SeedDomain::NewGame));
        // Still strict: an id nobody has defined is not silently accepted,
        // because a mistyped domain would otherwise seed nothing and leave the
        // run reproducible only by luck.
        assert_eq!(SeedDomain::from_ffi(0), None);
        assert_eq!(SeedDomain::from_ffi(4), Some(SeedDomain::CampaignBattle));
        assert_eq!(SeedDomain::from_ffi(5), None);
        assert_eq!(SeedDomain::from_ffi(u32::MAX), None);

        let first = SeedApplication {
            domain: SeedDomain::SuperMeleeBattle,
            seed: 0x55AA_2317,
        };
        let second = first.clone();
        assert_eq!(first, second);
    }

    #[test]
    fn each_line_independently_parses() {
        let recs: Vec<_> = (0..5)
            .map(|i| TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: i,
                input_seen: i,
                present_seen: 0,
                elapsed_ms: i * 100,
                kind: RecordKind::InputTick,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: None,
                activity: None,
                readiness: None,
                command_acknowledgement: None,
                checkpoint: None,
                failure: None,
                native_battle: None,
            })
            .collect();
        let lines: Vec<_> = recs.iter().map(|r| r.to_jsonl().unwrap()).collect();
        let jsonl = lines.concat();
        for (i, line) in jsonl.lines().enumerate() {
            let parsed = TraceRecord::from_jsonl(line).unwrap();
            assert_eq!(parsed.sequence, i as u64);
        }
    }

    #[test]
    fn record_rejects_missing_newline_independent_parse() {
        // Each line is independent; missing fields cause parse failure.
        let bad = r#"{"schema":2}"#;
        assert!(TraceRecord::from_jsonl(bad).is_err());
    }

    #[test]
    fn schema_version_is_two() {
        // The record set gained readiness, command acknowledgement,
        // checkpoint, and failure records, so retained evidence must
        // declare schema 2.
        const _: () = assert!(TraceRecord::SCHEMA == 2);
        assert_eq!(TraceRecord::SCHEMA, 2);
    }

    #[test]
    fn readiness_checkpoint_and_failure_records_roundtrip() {
        let records = [
            TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 0,
                input_seen: 0,
                present_seen: 0,
                elapsed_ms: 10,
                kind: RecordKind::Readiness,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: None,
                activity: None,
                readiness: Some(ReadinessEvidence {
                    subject: "main_menu".into(),
                    observation: "restart_menu_first_frame_initialized".into(),
                }),
                command_acknowledgement: None,
                checkpoint: None,
                failure: None,
                native_battle: None,
            },
            TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 1,
                input_seen: 3,
                present_seen: 5,
                elapsed_ms: 400,
                kind: RecordKind::Checkpoint,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: None,
                activity: None,
                readiness: None,
                command_acknowledgement: None,
                checkpoint: Some(CheckpointEvidence {
                    id: "after_main_menu".into(),
                }),
                failure: None,
                native_battle: None,
            },
            TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 2,
                input_seen: 4,
                present_seen: 6,
                elapsed_ms: 500,
                kind: RecordKind::Failure,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: None,
                activity: None,
                readiness: None,
                command_acknowledgement: None,
                checkpoint: None,
                failure: Some(FailureEvidence {
                    classification: "capture_encode".into(),
                    detail: "PNG encoder rejected a zero-size frame".into(),
                }),
                native_battle: None,
            },
        ];

        for record in &records {
            let parsed = TraceRecord::from_jsonl(&record.to_jsonl().unwrap()).unwrap();
            assert_eq!(parsed, *record);
        }

        // A failure record is retained evidence of a survived fault, so it
        // must stay distinguishable from the single end-of-run terminal
        // record: different kind tag, and no terminal reason of its own.
        let failure_jsonl = records[2].to_jsonl().unwrap();
        assert!(failure_jsonl.contains(r#""kind":"failure""#));
        assert!(!failure_jsonl.contains("terminal_reason"));
        assert_ne!(records[2].kind, RecordKind::Terminal);
        assert_ne!(records[2].kind, RecordKind::RunEnd);
    }

    #[test]
    fn command_acknowledgement_records_roundtrip_every_outcome() {
        for outcome in [
            AckOutcome::Accepted,
            AckOutcome::RejectedBadNonce,
            AckOutcome::RejectedReplay,
            AckOutcome::RejectedUnknownCommand,
            AckOutcome::RejectedPushFailed,
        ] {
            let record = TraceRecord {
                schema: TraceRecord::SCHEMA,
                run: 1,
                sequence: 0,
                input_seen: 0,
                present_seen: 0,
                elapsed_ms: 1,
                kind: RecordKind::CommandAcknowledgement,
                label: None,
                from: None,
                to: None,
                terminal_reason: None,
                seed_application: None,
                presentation: None,
                activity: None,
                readiness: None,
                command_acknowledgement: Some(CommandAcknowledgement {
                    command: "tap_down".into(),
                    nonce: "2a".repeat(32),
                    outcome,
                }),
                checkpoint: None,
                failure: None,
                native_battle: None,
            };
            let parsed = TraceRecord::from_jsonl(&record.to_jsonl().unwrap()).unwrap();
            assert_eq!(parsed, record);
        }
    }

    #[test]
    fn typed_append_preserves_legacy_bytes_across_a_canceled_gap() {
        let commit = OrderedCommit::new();
        let first = commit.reserve().unwrap();
        let canceled = commit.reserve().unwrap();
        let last = commit.reserve().unwrap();
        let record = |sequence| crate::automation::input::input_trace_record(sequence, 7, 3, 2, 4);
        assert_eq!(
            record(0).to_jsonl().unwrap(),
            concat!(
                r#"{"schema":2,"run":0,"sequence":0,"input_seen":3,"present_seen":0,"elapsed_ms":7,"kind":"input_tick","label":"key_2=4"}"#,
                "\n"
            )
        );
        last.append(record(999)).unwrap();
        first.append(record(999)).unwrap();
        drop(canceled);
        let mut bytes = Vec::new();
        commit.publish_all(&mut bytes).unwrap();
        let expected = record(0).to_jsonl().unwrap() + &record(2).to_jsonl().unwrap();
        assert_eq!(bytes, expected.as_bytes());
        commit.append(record(999)).unwrap();
        commit.publish_all(&mut bytes).unwrap();
        assert_eq!(
            bytes,
            (expected + &record(3).to_jsonl().unwrap()).as_bytes()
        );
    }

    #[test]
    fn last_representable_sequence_publishes_before_exhaustion_is_fatal() {
        let commit = OrderedCommit::new();
        {
            let mut state = commit.inner.state.lock();
            state.next_to_reserve = u64::MAX - 1;
            state.next_to_publish = u64::MAX - 1;
        }
        let record = crate::automation::input::input_trace_record(u64::MAX - 1, 1, 0, 0, 0);
        commit.append(record.clone()).unwrap();
        let mut bytes = Vec::new();
        commit.publish_all(&mut bytes).unwrap();
        assert_eq!(bytes, record.to_jsonl().unwrap().as_bytes());
        assert_eq!(commit.next_sequence(), u64::MAX);
        assert_eq!(commit.inner.state.lock().next_to_publish, u64::MAX);
        assert_eq!(
            commit.append(record.clone()).unwrap_err().to_string(),
            "trace sequence exhausted"
        );
        assert!(commit.append(record).is_err());
        assert!(commit.publish_all(&mut Vec::new()).is_err());
        assert!(commit.inner.state.lock().pending.is_empty());
    }

    #[test]
    fn flush_failure_rejects_reserved_and_future_appends_with_the_original_cause() {
        struct FlushFailure;
        impl Write for FlushFailure {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "trace flush denied",
                ))
            }
        }
        let commit = OrderedCommit::new();
        let record = crate::automation::input::input_trace_record(0, 1, 0, 0, 0);
        commit.append(record.clone()).unwrap();
        let outstanding = commit.reserve().unwrap();
        let first = commit.publish_all(&mut FlushFailure).unwrap_err();
        let late = outstanding.append(record.clone()).unwrap_err();
        let future = commit.append(record).unwrap_err();
        for error in [
            first,
            late,
            future,
            commit.publish_all(&mut Vec::new()).unwrap_err(),
        ] {
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(error.to_string(), "trace flush denied");
            assert!(std::error::Error::source(&error).is_some());
        }
        assert_eq!(commit.next_sequence(), 2);
    }

    // --- OrderedCommit: sequential publication ---
    #[test]
    fn latched_sink_failure_never_reports_success() {
        let commit = OrderedCommit::new();
        commit
            .append(crate::automation::input::input_trace_record(0, 1, 0, 0, 0))
            .unwrap();
        let mut sink = [0_u8; 0].as_mut_slice();
        let error = commit.publish_all(&mut sink).unwrap_err();
        let mut later_sink = Vec::new();
        let later_error = commit.publish_all(&mut later_sink).unwrap_err();
        assert_eq!(error.to_string(), later_error.to_string());
        assert!(later_sink.is_empty());
    }

    #[test]
    fn sequence_exhaustion_never_reuses_a_reservation() {
        let commit = OrderedCommit::new();
        commit.inner.state.lock().next_to_reserve = u64::MAX;
        assert!(commit.reserve().is_err());
        assert!(commit.reserve().is_err());
        assert_eq!(commit.next_sequence(), u64::MAX);
        let error = commit.publish_all(&mut Vec::new()).unwrap_err();
        assert_eq!(error.to_string(), "trace sequence exhausted");
    }

    #[test]
    fn ordered_commit_sequential() {
        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        let r1 = oc.reserve().unwrap();
        let r2 = oc.reserve().unwrap();

        r0.commit_raw("rec0\n".into());
        r1.commit_raw("rec1\n".into());
        r2.commit_raw("rec2\n".into());

        let mut sink = Vec::new();
        oc.publish_all(&mut sink).unwrap();
        let output = String::from_utf8(sink).unwrap();
        assert_eq!(output, "rec0\nrec1\nrec2\n");
    }

    // --- OrderedCommit: out-of-order completion publishes in order ---

    #[test]
    fn ordered_commit_out_of_order() {
        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        let r1 = oc.reserve().unwrap();
        let r2 = oc.reserve().unwrap();

        // Drop in reverse order.
        r2.commit_raw("rec2\n".into());
        r1.commit_raw("rec1\n".into());
        r0.commit_raw("rec0\n".into());

        let mut sink = Vec::new();
        oc.publish_all(&mut sink).unwrap();
        let output = String::from_utf8(sink).unwrap();
        assert_eq!(output, "rec0\nrec1\nrec2\n");
    }

    // --- OrderedCommit: dropped reservation cancels (no gap) ---

    #[test]
    fn dropped_reservation_cancels_no_gap() {
        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        let _r1 = oc.reserve().unwrap(); // will be dropped (cancelled)
        let r2 = oc.reserve().unwrap();

        r0.commit_raw("rec0\n".into());
        drop(_r1); // cancelled
        r2.commit_raw("rec2\n".into());

        let mut sink = Vec::new();
        oc.publish_all(&mut sink).unwrap();
        let output = String::from_utf8(sink).unwrap();
        // rec0 published, seq1 cancelled (no gap), rec2 published
        assert_eq!(output, "rec0\nrec2\n");
    }

    // --- OrderedCommit: first sink failure rejects later success ---

    #[test]
    fn first_sink_failure_rejects_later_success() {
        // Use a writer that always fails.
        struct FailingWriter;
        impl Write for FailingWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("sink fail"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        let r1 = oc.reserve().unwrap();

        r0.commit_raw("rec0\n".into());
        r1.commit_raw("rec1\n".into());

        let mut sink = FailingWriter;
        let _ = oc.publish_all(&mut sink);
        assert!(oc.has_failed());
    }

    // --- OrderedCommit: cancelled slots advance cursor ---

    #[test]
    fn cancelled_slots_advance_cursor() {
        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        let r1 = oc.reserve().unwrap();
        let r2 = oc.reserve().unwrap();

        r0.commit_raw("rec0\n".into());
        r1.cancel();
        r2.commit_raw("rec2\n".into());

        let mut sink = Vec::new();
        oc.publish_all(&mut sink).unwrap();
        let output = String::from_utf8(sink).unwrap();
        assert_eq!(output, "rec0\nrec2\n");
    }

    // --- OrderedCommit: no runtime mutex needed ---

    #[test]
    fn publish_all_does_not_require_runtime_mutex() {
        // This is a structural test: publish_all takes &mut dyn Write, not a
        // runtime mutex. The ordered commit uses its own internal Mutex +
        // Condvar.
        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        r0.commit_raw("rec0\n".into());
        let mut sink = Vec::new();
        oc.publish_all(&mut sink).unwrap();
    }

    // --- OrderedCommit: explicit cancel does not leave gap ---

    #[test]
    fn explicit_cancel_no_gap() {
        let oc = OrderedCommit::new();
        let r0 = oc.reserve().unwrap();
        let r1 = oc.reserve().unwrap();
        let r2 = oc.reserve().unwrap();

        r0.commit_raw("rec0\n".into());
        r1.cancel();
        r2.commit_raw("rec2\n".into());

        let mut sink = Vec::new();
        oc.publish_all(&mut sink).unwrap();

        let output = String::from_utf8(sink).unwrap();
        assert_eq!(output, "rec0\nrec2\n");
    }

    #[test]
    fn next_sequence_observes_without_reserving() {
        let commit = OrderedCommit::new();
        assert_eq!(commit.next_sequence(), 0);
        assert_eq!(commit.next_sequence(), 0);

        let first = commit.reserve().unwrap();
        assert_eq!(commit.next_sequence(), 1);
        let second = commit.reserve().unwrap();
        assert_eq!(second.sequence(), 1);
        assert_eq!(commit.next_sequence(), 2);

        first.cancel();
        second.cancel();
        commit.publish_all(&mut Vec::new()).unwrap();
    }
}
