//! Live domain evidence and its legacy JSONL projection.

use super::{outcome::TerminalClass, script::PlayerKey, trace::*};
use uqm_engine::graphics::presentation_diagnostics::PresentationSample;

pub(super) enum Event<'a> {
    RunStart,
    RunEnd(Option<TerminalClass>),
    InputTick,
    Seed(SeedApplication),
    Presentation(PresentationEvidence),
    Capture {
        label: &'a str,
        frame: PresentationEvidence,
    },
    Checkpoint {
        id: String,
        frame: PresentationEvidence,
    },
    Readiness {
        proof: ReadinessEvidence,
        frame: Option<PresentationEvidence>,
    },
    Activity(ActivityEvidence),
    NativeBattle(Box<NativeBattleEvidence>),
    NativeGraphics {
        count: u64,
        samples: &'a [PresentationSample],
    },
    Semantic(Semantic),
}

pub(super) enum Semantic {
    Diagnostic(String),
    PlayerApplied {
        key: PlayerKey,
        intended: i32,
    },
    PlayerObserved {
        key: PlayerKey,
        intended: i32,
        current: i32,
        pulsed: i32,
    },
    Presentations(u64),
    BattleFrames {
        count: u64,
        minimum: u64,
    },
}

impl Semantic {
    pub(super) fn battle_frames(count: u64, minimum: u64) -> Option<Self> {
        (count >= minimum).then_some(Self::BattleFrames { count, minimum })
    }

    pub(super) fn legacy_label(self) -> String {
        match self {
            Self::Diagnostic(label) => label,
            Self::PlayerApplied { key, intended } => format!("player_input:key={key:?}:value={intended}"),
            Self::PlayerObserved { key, intended, current, pulsed } => format!(
                "player_input_observed:key={key:?}:intended={intended}:current={current}:pulsed={pulsed}"
            ),
            Self::Presentations(count) => format!("wait_presentations:{count}"),
            Self::BattleFrames { count, minimum } => format!("battle_frames_reached:count={count}:minimum={minimum}"),
        }
    }
}

impl Event<'_> {
    fn kind(&self) -> RecordKind {
        match self {
            Self::RunStart => RecordKind::RunStart,
            Self::RunEnd(_) => RecordKind::RunEnd,
            Self::InputTick => RecordKind::InputTick,
            Self::Seed(_) => RecordKind::SeedApplication,
            Self::Presentation(_) => RecordKind::Presentation,
            Self::Capture { .. } => RecordKind::Capture,
            Self::Checkpoint { .. } => RecordKind::Checkpoint,
            Self::Readiness { .. } => RecordKind::Readiness,
            Self::NativeBattle(_) => RecordKind::NativeBattle,
            Self::NativeGraphics { .. } => RecordKind::NativeGraphics,
            Self::Activity(_) | Self::Semantic(_) => RecordKind::SemanticAssertion,
        }
    }

    pub(super) fn project(
        self,
        input_seen: u64,
        present_seen: u64,
        elapsed_ms: u64,
    ) -> TraceRecord {
        let mut record = TraceRecord::header(self.kind(), input_seen, present_seen, elapsed_ms);
        match self {
            Self::RunStart | Self::InputTick => {}
            Self::RunEnd(class) => {
                record.terminal_reason = class
                    .and_then(|class| serde_json::to_value(class).ok())
                    .and_then(|value| value.as_str().map(str::to_owned));
            }
            Self::Seed(seed) => record.seed_application = Some(seed),
            Self::Presentation(frame) => record.presentation = Some(frame),
            Self::Capture { label, frame } => {
                record.label = Some(format!("{label}_gen{}", frame.generation));
                record.presentation = Some(frame);
            }
            Self::Checkpoint { id, frame } => {
                record.label = Some(format!("{id}_gen{}", frame.generation));
                record.presentation = Some(frame);
                record.checkpoint = Some(CheckpointEvidence { id });
            }
            Self::Readiness { proof, frame } => {
                record.readiness = Some(proof);
                record.presentation = frame;
            }
            Self::Activity(evidence) => {
                record.label = Some(
                    if evidence.passed {
                        "activity_assertion_passed"
                    } else {
                        "activity_assertion_failed"
                    }
                    .into(),
                );
                record.activity = Some(evidence);
            }
            Self::NativeBattle(proof) => record.native_battle = Some(*proof),
            Self::NativeGraphics { count, samples } => {
                record.label = Some(
                    serde_json::json!({"readback_count": count, "samples": samples}).to_string(),
                );
            }
            Self::Semantic(evidence) => record.label = Some(evidence.legacy_label()),
        }
        record
    }
}
