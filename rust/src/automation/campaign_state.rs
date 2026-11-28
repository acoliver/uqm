//! Read-only campaign state for `assert_state` and `wait_for_state`.
//!
//! A script names the values it expects by key (`story:MOONBASE_DESTROYED`,
//! `sis:fuel`, `activity`, ...) and compares each with a closed set of
//! operators. Keys are validated when the script is parsed, so a misspelled
//! story bit fails admission instead of reading zero at run time.
//!
//! The comparison is pure: values come from a [`StateSource`], which is the
//! live game on the game thread and a fake in tests. A value the source cannot
//! read is reported as unavailable and never compares as zero, so
//! `story:X eq 0` cannot pass before the game state exists.

use std::fmt;
#[cfg(test)]
use uqm_engine::World;

use serde::{Deserialize, Serialize};

use uqm_engine::StoryKey;

/// A value a script can observe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateKey {
    /// `GLOBAL(CurrentActivity)`, the whole word.
    Activity,
    Ending(u8),
    BossRemaining,
    BossDestroyed,
    BossGateOpen,
    BossGateEntered,
    BossBombCarrier,
    BossSelectedSpecies,
    StarCurrent,
    HyperX,
    HyperY,
    /// Whether the hyperspace flight velocity has reached zero on both axes.
    HyperStopped,
    /// The flagship is present and no longer suppressing flight callbacks for a transition.
    HyperReady,
    SolarFlightFrames,
    StarmapCursorX,
    StarmapCursorY,
    /// `GLOBAL_SIS(FuelOnBoard)`, raw fuel points.
    SisFuel,
    /// `GLOBAL_SIS(ResUnits)`.
    SisRu,
    /// `GLOBAL_SIS(CrewEnlisted)`; `0xffff` is the game's dead-flagship value.
    SisCrew,
    /// `GLOBAL_SIS(NumLanders)`.
    SisLanders,
    SisDrive(u8),
    SisJet(u8),
    SisModule(u8),
    SisMineralMass,
    EscortCount,
    EscortSpecies(u8),
    CyborgEnabled,
    CombatSpeed,
    EncounterMenu,
    /// A live dialogue boundary published by the conversation frame loop.
    Comm(CommBoundary),
    DateDay,
    DateMonth,
    DateYear,
    /// 1 once the main loop has ended a game because the flagship was
    /// destroyed (`CrewEnlisted == 0xffff`), 0 before. Never cleared during a run.
    FlagshipDestroyed,
    /// Ships left on side 0 of the battle in progress, or of the last one
    /// (`battle_counter[0]`).
    BattleShipsP1,
    /// Ships left on side 1 (`battle_counter[1]`).
    BattleShipsP2,
    /// A named story bit from `STATE_KEYS`.
    Story(StoryKey),
}

/// Dialogue boundaries a script can wait for between nested conversation loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommBoundary {
    /// Responses are offered and the response phase accepts input.
    ResponsesReady,
    /// How many responses the current list offers.
    ResponseCount,
    /// A replay of the last alien speech is running.
    ReplayActive,
    /// A summary page has been drawn and accepts paging input.
    SummaryPageReady,
}

impl StateKey {
    fn comm_key(text: &str) -> Option<Self> {
        let boundary = match text {
            "comm:responses_ready" => CommBoundary::ResponsesReady,
            "comm:response_count" => CommBoundary::ResponseCount,
            "comm:replay_active" => CommBoundary::ReplayActive,
            "comm:summary_page_ready" => CommBoundary::SummaryPageReady,
            _ => return None,
        };
        Some(Self::Comm(boundary))
    }

    fn navigation_key(text: &str) -> Option<Self> {
        match text {
            "star:current" => Some(Self::StarCurrent),
            "hyper:x" => Some(Self::HyperX),
            "hyper:y" => Some(Self::HyperY),
            "hyper:stopped" => Some(Self::HyperStopped),
            "hyper:ready" => Some(Self::HyperReady),
            "solar:flight_frames" => Some(Self::SolarFlightFrames),
            "starmap:cursor_x" => Some(Self::StarmapCursorX),
            "starmap:cursor_y" => Some(Self::StarmapCursorY),
            _ => None,
        }
    }

    /// Parse a script key.
    ///
    /// # Errors
    ///
    /// Returns a message naming the accepted forms when the key is unknown.
    pub fn parse(text: &str) -> Result<Self, String> {
        if let Some(name) = text.strip_prefix("story:") {
            return StoryKey::from_name(name)
                .map(Self::Story)
                .ok_or_else(|| format!("unknown story bit '{name}'"));
        }
        for (prefix, slots, make) in [
            ("sis:drive:", 11, Self::SisDrive as fn(u8) -> Self),
            ("sis:jet:", 8, Self::SisJet as fn(u8) -> Self),
            ("sis:module:", 16, Self::SisModule as fn(u8) -> Self),
        ] {
            if let Some(slot) = text.strip_prefix(prefix) {
                return slot
                    .parse::<u8>()
                    .ok()
                    .filter(|slot| *slot < slots)
                    .map(make)
                    .ok_or_else(|| format!("invalid fitting slot '{text}'"));
            }
        }
        if let Some(species) = text.strip_prefix("escorts:species:") {
            return species
                .parse::<u8>()
                .ok()
                .filter(|race| *race < 25)
                .map(Self::EscortSpecies)
                .ok_or_else(|| format!("invalid escort race '{text}'"));
        }
        if let Some(key) = Self::navigation_key(text).or_else(|| Self::comm_key(text)) {
            return Ok(key);
        }
        match text {
            "ending:won" => Ok(Self::Ending(0)),
            "ending:presentation_started" => Ok(Self::Ending(1)),
            "ending:presentation_completed" => Ok(Self::Ending(2)),
            "ending:credits_started" => Ok(Self::Ending(3)),
            "ending:credits_completed" => Ok(Self::Ending(4)),
            "ending:credits_controls_ready" => Ok(Self::Ending(5)),
            "samatra:remaining" => Ok(Self::BossRemaining),
            "samatra:destroyed" => Ok(Self::BossDestroyed),
            "samatra:gate_open" => Ok(Self::BossGateOpen),
            "samatra:gate_entered" => Ok(Self::BossGateEntered),
            "samatra:bomb_carrier" => Ok(Self::BossBombCarrier),
            "samatra:selected_species" => Ok(Self::BossSelectedSpecies),
            "activity" => Ok(Self::Activity),
            "escorts:count" => Ok(Self::EscortCount),
            "combat:cyborg" => Ok(Self::CyborgEnabled),
            "combat:speed" => Ok(Self::CombatSpeed),
            "encounter:menu" => Ok(Self::EncounterMenu),
            "sis:fuel" => Ok(Self::SisFuel),
            "sis:ru" => Ok(Self::SisRu),
            "sis:crew" => Ok(Self::SisCrew),
            "sis:landers" => Ok(Self::SisLanders),
            "sis:mineral_mass" => Ok(Self::SisMineralMass),
            "date:day" => Ok(Self::DateDay),
            "date:month" => Ok(Self::DateMonth),
            "date:year" => Ok(Self::DateYear),
            "game:flagship_destroyed" => Ok(Self::FlagshipDestroyed),
            "battle:ships_p1" => Ok(Self::BattleShipsP1),
            "battle:ships_p2" => Ok(Self::BattleShipsP2),
            _ => Err(format!(
                "unknown state key '{text}'; use activity, sis:fuel|ru|crew|landers, \
                 date:day|month|year, star:current, hyper:x|y|stopped|ready, starmap:cursor_x|cursor_y, game:flagship_destroyed, battle:ships_p1|p2 or story:NAME"
            )),
        }
    }

    /// The largest value the underlying field can hold.
    #[must_use]
    pub fn max_value(self) -> u32 {
        match self {
            Self::Ending(_)
            | Self::BossGateOpen
            | Self::BossGateEntered
            | Self::BossBombCarrier => 1,
            Self::BossRemaining | Self::BossDestroyed => 8,
            Self::BossSelectedSpecies => 26,
            Self::StarCurrent => (crate::savegame::runtime::star::NUM_SOLAR_SYSTEMS - 1) as u32,
            Self::HyperX | Self::HyperY => i32::MAX as u32,
            Self::StarmapCursorX | Self::StarmapCursorY => 9999,
            Self::Activity | Self::SisCrew | Self::DateYear | Self::SisMineralMass => {
                u32::from(u16::MAX)
            }
            Self::SisFuel | Self::SisRu | Self::SolarFlightFrames => u32::MAX,
            Self::SisLanders
            | Self::DateDay
            | Self::DateMonth
            | Self::SisDrive(_)
            | Self::SisJet(_)
            | Self::SisModule(_) => u32::from(u8::MAX),
            Self::FlagshipDestroyed
            | Self::CyborgEnabled
            | Self::EncounterMenu
            | Self::Comm(
                CommBoundary::ResponsesReady
                | CommBoundary::ReplayActive
                | CommBoundary::SummaryPageReady,
            )
            | Self::HyperStopped
            | Self::HyperReady => 1,
            Self::Comm(CommBoundary::ResponseCount) => 8,
            Self::CombatSpeed => 3,
            Self::EscortCount | Self::EscortSpecies(_) => 12,
            Self::BattleShipsP1 | Self::BattleShipsP2 => u32::from(u8::MAX),
            Self::Story(key) => (1u32 << (key.end() - key.start() + 1)) - 1,
        }
    }
}

/// How an observed value is compared with the expected one.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StateOp {
    Eq,
    Ne,
    Ge,
    Le,
}

impl StateOp {
    fn holds(self, observed: u32, wanted: u32) -> bool {
        match self {
            Self::Eq => observed == wanted,
            Self::Ne => observed != wanted,
            Self::Ge => observed >= wanted,
            Self::Le => observed <= wanted,
        }
    }
}

impl fmt::Display for StateOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Ge => "ge",
            Self::Le => "le",
        })
    }
}

/// One comparison, with its key resolved when the script loads.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(try_from = "RawStateCondition")]
pub struct StateCondition {
    key: String,
    #[serde(skip)]
    state_key: StateKey,
    pub op: StateOp,
    pub value: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStateCondition {
    key: String,
    op: StateOp,
    value: u32,
}

impl TryFrom<RawStateCondition> for StateCondition {
    type Error = String;

    fn try_from(raw: RawStateCondition) -> Result<Self, Self::Error> {
        Ok(Self {
            state_key: StateKey::parse(&raw.key)?,
            key: raw.key,
            op: raw.op,
            value: raw.value,
        })
    }
}

impl StateCondition {
    /// The script spelling retained for trace labels and offline checks.
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// Every condition must hold.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StatePredicate {
    pub all: Vec<StateCondition>,
}

impl StatePredicate {
    /// Reject an empty predicate, unknown keys and values the field cannot hold.
    ///
    /// # Errors
    ///
    /// Returns a message describing the first invalid condition.
    pub fn validate(&self) -> Result<(), String> {
        if self.all.is_empty() {
            return Err("predicate needs at least one condition in 'all'".into());
        }
        for condition in &self.all {
            let key = condition.state_key;
            if condition.value > key.max_value() {
                return Err(format!(
                    "value {} exceeds the maximum {} for '{}'",
                    condition.value,
                    key.max_value(),
                    condition.key
                ));
            }
        }
        Ok(())
    }
}

/// Where observed values come from.
pub trait StateSource {
    /// The current value, or `None` when it cannot be read.
    fn read(&self, key: StateKey) -> Option<u32>;
}

/// The result of comparing a predicate with a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation {
    /// Each condition's key with the value read, in predicate order.
    pub observed: Vec<(String, Option<u32>)>,
    /// True when every value was readable and every comparison held.
    pub held: bool,
}

/// Read every key of `predicate` once and compare.
///
/// The predicate must have passed [`StatePredicate::validate`].
#[must_use]
pub fn evaluate(predicate: &StatePredicate, source: &dyn StateSource) -> Evaluation {
    let mut held = true;
    let observed = predicate
        .all
        .iter()
        .map(|condition| {
            let value = source.read(condition.state_key);
            held &= value.is_some_and(|value| condition.op.holds(value, condition.value));
            (condition.key.clone(), value)
        })
        .collect();
    Evaluation { observed, held }
}

impl Evaluation {
    /// A trace label of the form `prefix|key=value|...`.
    ///
    /// A key that could not be read prints `unavailable`, which no offline
    /// check accepts as a number.
    #[must_use]
    pub fn label(&self, prefix: &str) -> String {
        let mut label = prefix.to_string();
        for (key, value) in &self.observed {
            match value {
                Some(value) => label.push_str(&format!("|{key}={value}")),
                None => label.push_str(&format!("|{key}=unavailable")),
            }
        }
        label
    }

    /// A failure label that also carries what each condition required.
    #[must_use]
    pub fn failure_label(&self, prefix: &str, predicate: &StatePredicate) -> String {
        let mut label = self.label(prefix);
        for condition in &predicate.all {
            label.push_str(&format!(
                "|want:{}:{}:{}",
                condition.key, condition.op, condition.value
            ));
        }
        label
    }
}

/// Whether a retained `prefix|key=value|...` label proves `predicate`.
///
/// Re-checks the recorded numbers against the script's own conditions, so a
/// label from a different predicate or an unavailable value never satisfies it.
#[must_use]
pub fn label_satisfies(label: &str, prefix: &str, predicate: &StatePredicate) -> bool {
    let mut fields = label.split('|');
    if fields.next() != Some(prefix) {
        return false;
    }
    let mut conditions = predicate.all.iter();
    for field in fields {
        let (Some(condition), Some((key, value))) = (conditions.next(), field.split_once('='))
        else {
            return false;
        };
        let Ok(value) = value.parse::<u32>() else {
            return false;
        };
        if key != condition.key || !condition.op.holds(value, condition.value) {
            return false;
        }
    }
    conditions.next().is_none()
}

/// The running game, read on the game thread.
pub struct LiveCampaign<'a> {
    pub world: &'a CampaignView,
    /// Reads the boss from the supplied context, only when a boss key is read:
    /// outside the Sa-Matra battle the ship queues it walks may be mid-rebuild.
    pub boss: &'a dyn Fn() -> BossObservation,
    pub ui: &'a super::ui_observation::UiObservation,
    pub ending: super::ending::Ending,
    pub flagship_destroyed: bool,
}

pub use uqm_engine::observe::CampaignView;

pub type BossObservation = (
    uqm_engine::battle::observation::samatra::Events,
    Option<uqm_engine::battle::observation::samatra::Snapshot>,
);

fn read_menu_state(ui: &super::ui_observation::UiObservation, key: StateKey) -> u32 {
    match key {
        StateKey::EncounterMenu => u32::from(ui.encounter_menu_active()),
        StateKey::Comm(CommBoundary::ResponsesReady) => {
            let (active, _) = ui.communication_lifecycle();
            let (_, count, ready) = ui.communication_responses();
            u32::from(active && count > 0 && ready)
        }
        StateKey::Comm(CommBoundary::ResponseCount) => ui.communication_responses().1 as u32,
        StateKey::Comm(CommBoundary::ReplayActive) => {
            u32::from(ui.communication_replay_observation().1)
        }
        StateKey::Comm(CommBoundary::SummaryPageReady) => {
            u32::from(ui.communication_summary_ready())
        }
        _ => unreachable!("{key:?} is not a menu observation"),
    }
}

fn read_star_state(
    world: &CampaignView,
    ui: &super::ui_observation::UiObservation,
    key: StateKey,
) -> Option<u32> {
    use crate::automation::input_ffi;

    let observation =
        input_ffi::star_flight_observation(world, super::star_flight::StarTarget::SOL, ui)?;
    match key {
        StateKey::StarCurrent => observation.current_star.map(u32::from),
        StateKey::StarmapCursorX => observation.cursor.and_then(|(x, _)| u32::try_from(x).ok()),
        StateKey::StarmapCursorY => observation.cursor.and_then(|(_, y)| u32::try_from(y).ok()),
        _ => unreachable!(),
    }
}

fn read_hyperspace_state(
    world: &CampaignView,
    ui: &super::ui_observation::UiObservation,
    key: StateKey,
) -> Option<u32> {
    use crate::automation::input_ffi;
    match key {
        StateKey::HyperX => {
            input_ffi::hyperspace_position(world).and_then(|(x, _)| u32::try_from(x).ok())
        }
        StateKey::HyperY => {
            input_ffi::hyperspace_position(world).and_then(|(_, y)| u32::try_from(y).ok())
        }
        StateKey::HyperStopped => input_ffi::hyperspace_stopped(world, ui).map(u32::from),
        StateKey::HyperReady => (world.activity as u8 == 3 && !ui.conversation_snapshot().active)
            .then_some(u32::from(world.hyperspace_ready)),
        _ => unreachable!(),
    }
}

fn read_fitting(world: &CampaignView, key: StateKey) -> u32 {
    let value = match key {
        StateKey::SisDrive(slot) => world.flagship.drive_slots[usize::from(slot)],
        StateKey::SisJet(slot) => world.flagship.jet_slots[usize::from(slot)],
        StateKey::SisModule(slot) => world.flagship.module_slots[usize::from(slot)],
        _ => unreachable!(),
    };
    u32::from(value)
}

fn read_calendar_story(world: &CampaignView, key: StateKey) -> Option<u32> {
    match key {
        StateKey::Story(key) => world.story_value(key).map(u32::from),
        StateKey::DateDay => Some(u32::from(world.date.0)),
        StateKey::DateMonth => Some(u32::from(world.date.1)),
        StateKey::DateYear => Some(u32::from(world.date.2)),
        _ => unreachable!(),
    }
}

impl StateSource for LiveCampaign<'_> {
    fn read(&self, key: StateKey) -> Option<u32> {
        use crate::automation::input_ffi;
        let boss_observation = self.boss;
        let world = self.world;
        match key {
            StateKey::Ending(index) => {
                let e = self.ending;
                Some(u32::from(
                    [
                        e.won,
                        e.presentation_started,
                        e.presentation_completed,
                        e.credits_started,
                        e.credits_completed,
                        e.credits_controls_ready,
                    ][usize::from(index)],
                ))
            }
            StateKey::BossDestroyed => Some(boss_observation().0.destroyed.count_ones()),
            StateKey::BossGateEntered => Some(u32::from(boss_observation().0.gate_entered)),
            StateKey::BossRemaining
            | StateKey::BossGateOpen
            | StateKey::BossBombCarrier
            | StateKey::BossSelectedSpecies => boss_observation().1.and_then(|s| match key {
                StateKey::BossRemaining => Some(u32::from(s.remaining)),
                StateKey::BossGateOpen => Some(u32::from(s.gate_open)),
                StateKey::BossBombCarrier => Some(u32::from(s.bomb_carrier)),
                StateKey::BossSelectedSpecies => s.selected_species,
                _ => unreachable!(),
            }),
            StateKey::StarCurrent | StateKey::StarmapCursorX | StateKey::StarmapCursorY => {
                read_star_state(world, self.ui, key)
            }
            StateKey::HyperX | StateKey::HyperY | StateKey::HyperStopped | StateKey::HyperReady => {
                read_hyperspace_state(world, self.ui, key)
            }
            StateKey::SolarFlightFrames => self
                .ui
                .solar_snapshot()
                .filter(|snapshot| snapshot.flight_admission)
                .map(|snapshot| snapshot.completed_flight_frames),
            StateKey::Story(_) | StateKey::DateDay | StateKey::DateMonth | StateKey::DateYear => {
                read_calendar_story(world, key)
            }
            StateKey::Activity => Some(u32::from(world.activity)),
            StateKey::SisDrive(_) | StateKey::SisJet(_) | StateKey::SisModule(_) => {
                Some(read_fitting(world, key))
            }
            StateKey::SisMineralMass => Some(u32::from(world.flagship.total_element_mass)),
            StateKey::EncounterMenu | StateKey::Comm(_) => Some(read_menu_state(self.ui, key)),
            StateKey::EscortCount => {
                input_ffi::escort_roster(world).map(|ships| ships.len() as u32)
            }
            StateKey::EscortSpecies(race) => input_ffi::escort_roster(world).map(|ships| {
                ships
                    .iter()
                    .filter(|(id, crew)| *id == race && *crew > 0)
                    .count() as u32
            }),
            StateKey::CyborgEnabled => {
                input_ffi::cyborg_settings(world).map(|(enabled, _)| u32::from(enabled))
            }
            StateKey::CombatSpeed => {
                input_ffi::cyborg_settings(world).map(|(_, speed)| u32::from(speed))
            }
            StateKey::SisFuel => input_ffi::ship_resources(world).map(|(fuel, _)| fuel),
            StateKey::SisRu => input_ffi::ship_resources(world).map(|(_, ru)| ru),
            StateKey::SisCrew => {
                input_ffi::sis_crew_and_landers(world).map(|(crew, _)| u32::from(crew))
            }
            StateKey::SisLanders => {
                input_ffi::sis_crew_and_landers(world).map(|(_, landers)| u32::from(landers))
            }
            StateKey::FlagshipDestroyed => Some(u32::from(self.flagship_destroyed)),
            StateKey::BattleShipsP1 => input_ffi::battle_fleets(world).map(|(p1, _)| u32::from(p1)),
            StateKey::BattleShipsP2 => input_ffi::battle_fleets(world).map(|(_, p2)| u32::from(p2)),
        }
    }
}

#[cfg(test)]
pub(crate) fn empty_view() -> CampaignView {
    CampaignView::from_world(&World::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_equipment_and_date_come_from_the_supplied_typed_view() {
        let ui = super::super::ui_observation::UiObservation::default();
        let mut world = empty_view();
        world.flagship.drive_slots[10] = 19;
        world.flagship.jet_slots[7] = 23;
        world.flagship.module_slots[15] = 31;
        world.flagship.total_element_mass = 47;
        world.date = (17, 8, 2161);
        let campaign = LiveCampaign {
            ui: &ui,
            boss: &BossObservation::default,
            ending: Default::default(),
            world: &world,
            flagship_destroyed: false,
        };
        for (key, value) in [
            (StateKey::SisDrive(10), 19),
            (StateKey::SisJet(7), 23),
            (StateKey::SisModule(15), 31),
            (StateKey::SisMineralMass, 47),
            (StateKey::DateDay, 17),
            (StateKey::DateMonth, 8),
            (StateKey::DateYear, 2161),
        ] {
            assert_eq!(campaign.read(key), Some(value));
        }
    }

    #[test]
    fn communication_predicates_follow_live_response_replay_and_summary_boundaries() {
        let ui = super::super::ui_observation::UiObservation::default();
        let world = empty_view();
        let campaign = LiveCampaign {
            ui: &ui,
            boss: &|| panic!("communication read the boss"),
            ending: Default::default(),
            world: &world,
            flagship_destroyed: false,
        };
        let read = |name| campaign.read(StateKey::parse(name).unwrap());
        assert_eq!(read("comm:responses_ready"), Some(0));
        ui.begin_communication();
        ui.observe_communication_responses(2);
        assert_eq!(read("comm:response_count"), Some(2));
        assert_eq!(read("comm:responses_ready"), Some(0));
        ui.set_communication_responses_ready(true);
        assert_eq!(read("comm:responses_ready"), Some(1));
        ui.set_communication_responses_ready(false);
        ui.observe_communication_replay(true);
        assert_eq!(read("comm:replay_active"), Some(1));
        assert_eq!(read("comm:responses_ready"), Some(0));
        ui.observe_communication_replay(false);
        assert_eq!(read("comm:replay_active"), Some(0));
        assert_eq!(read("comm:responses_ready"), Some(0));
        ui.observe_communication_summary(true);
        assert_eq!(read("comm:summary_page_ready"), Some(1));
        ui.observe_communication_summary(false);
        assert_eq!(read("comm:summary_page_ready"), Some(0));
        assert_eq!(read("comm:responses_ready"), Some(0));
        ui.set_communication_responses_ready(true);
        assert_eq!(read("comm:responses_ready"), Some(1));
        ui.complete_communication();
        assert_eq!(read("comm:responses_ready"), Some(0));
    }

    #[test]
    fn only_boss_keys_read_the_boss() {
        let ui = super::super::ui_observation::UiObservation::default();
        let mut world = empty_view();
        world.date = (17, 8, 2161);
        let campaign = LiveCampaign {
            ui: &ui,
            boss: &|| panic!("boss read for a non-boss key"),
            ending: Default::default(),
            world: &world,
            flagship_destroyed: false,
        };
        assert_eq!(campaign.read(StateKey::DateDay), Some(17));
        let reads = std::cell::Cell::new(0);
        let boss = || {
            reads.set(reads.get() + 1);
            BossObservation::default()
        };
        let campaign = LiveCampaign {
            boss: &boss,
            ..campaign
        };
        assert_eq!(campaign.read(StateKey::BossDestroyed), Some(0));
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn terminal_observation_comes_from_the_supplied_owner() {
        let ui = super::super::ui_observation::UiObservation::default();
        let world = empty_view();
        let running = LiveCampaign {
            ui: &ui,
            boss: &BossObservation::default,
            ending: Default::default(),
            world: &world,
            flagship_destroyed: false,
        };
        let destroyed = LiveCampaign {
            ui: &ui,
            boss: &BossObservation::default,
            ending: Default::default(),
            world: &world,
            flagship_destroyed: true,
        };
        assert_eq!(running.read(StateKey::FlagshipDestroyed), Some(0));
        assert_eq!(destroyed.read(StateKey::FlagshipDestroyed), Some(1));
        assert_eq!(running.read(StateKey::FlagshipDestroyed), Some(0));
    }

    #[test]
    fn each_boundary_copies_current_typed_campaign_values() {
        let mut world = World::new();
        world.story = Some(uqm_engine::world::story::StoryState::new());
        world.data.flagship.fuel_on_board = 100;
        world.set_story_state(uqm_engine::StoryKey::STARBASE_AVAILABLE, 1);
        let first = CampaignView::from_world(&world);
        world.data.flagship.fuel_on_board = 200;
        world.set_story_state(uqm_engine::StoryKey::STARBASE_AVAILABLE, 0);
        let second = CampaignView::from_world(&world);
        assert_eq!(first.flagship.fuel_on_board, 100);
        assert_eq!(first.story_value(StoryKey::STARBASE_AVAILABLE), Some(1));
        assert_eq!(second.flagship.fuel_on_board, 200);
        assert_eq!(second.story_value(StoryKey::STARBASE_AVAILABLE), Some(0));
        assert!(first.escorts.is_empty() && first.groups.is_empty());
        assert_eq!(first.velocity, (0, 0));
        assert_eq!(first.ship_position, (0, 0));
        assert_eq!(first.ship_facing, 0);
        assert_eq!(first.autopilot, (0, 0));
        assert_eq!(first.combat_flags, 0);
        assert_eq!(first.date, (0, 0, 0));
        assert_eq!(first.current_star, None);
        assert_eq!(first.contact_race, None);
    }

    #[test]
    fn boss_and_ending_keys_validate_widths_and_keep_unavailable_distinct_from_zero() {
        for (key, maximum) in [
            ("ending:won", 1),
            ("ending:presentation_started", 1),
            ("ending:presentation_completed", 1),
            ("ending:credits_started", 1),
            ("ending:credits_completed", 1),
            ("ending:credits_controls_ready", 1),
            ("samatra:remaining", 8),
            ("samatra:destroyed", 8),
            ("samatra:gate_open", 1),
            ("samatra:gate_entered", 1),
            ("samatra:bomb_carrier", 1),
            ("samatra:selected_species", 26),
        ] {
            assert_eq!(StateKey::parse(key).unwrap().max_value(), maximum);
            let mut wanted = StatePredicate {
                all: vec![StateCondition::try_from(RawStateCondition {
                    key: key.into(),
                    op: StateOp::Eq,
                    value: 0,
                })
                .unwrap()],
            };
            assert!(wanted.validate().is_ok());
            assert!(!evaluate(&wanted, &fake(&[])).held);
            wanted.all[0].value = maximum + 1;
            assert!(wanted.validate().is_err());
        }
        assert!(StateKey::parse("ending:win").is_err());
        assert!(StateKey::parse("samatra:generators").is_err());
    }

    #[test]
    fn escort_and_combat_keys_validate_and_never_invent_an_unavailable_roster() {
        assert_eq!(
            StateKey::parse("escorts:species:4"),
            Ok(StateKey::EscortSpecies(4))
        );
        for bad in [
            "escorts:species:25",
            "escorts:species:-1",
            "escorts:species:pkunk",
        ] {
            assert!(StateKey::parse(bad).is_err());
        }
        for key in [
            "escorts:count",
            "escorts:species:4",
            "combat:cyborg",
            "combat:speed",
        ] {
            let predicate = StatePredicate {
                all: vec![StateCondition::try_from(RawStateCondition {
                    key: key.into(),
                    op: StateOp::Eq,
                    value: 0,
                })
                .unwrap()],
            };
            assert!(predicate.validate().is_ok());
            assert!(!evaluate(&predicate, &fake(&[])).held);
        }
    }

    #[test]
    fn equipment_keys_validate_slot_bounds_and_byte_values() {
        for (key, expected) in [
            ("sis:drive:10", StateKey::SisDrive(10)),
            ("sis:jet:7", StateKey::SisJet(7)),
            ("sis:module:15", StateKey::SisModule(15)),
        ] {
            assert_eq!(StateKey::parse(key), Ok(expected));
            assert_eq!(expected.max_value(), 255);
        }
        for key in [
            "sis:drive:11",
            "sis:jet:8",
            "sis:module:16",
            "sis:module:-1",
            "sis:drive:x",
        ] {
            assert!(StateKey::parse(key).is_err(), "{key}");
        }
        assert!(StatePredicate {
            all: vec![StateCondition::try_from(RawStateCondition {
                key: "sis:drive:0".into(),
                op: StateOp::Eq,
                value: 256
            })
            .unwrap()]
        }
        .validate()
        .is_err());
    }

    struct Fake(Vec<(StateKey, u32)>);

    impl StateSource for Fake {
        fn read(&self, key: StateKey) -> Option<u32> {
            self.0
                .iter()
                .find(|(known, _)| *known == key)
                .map(|(_, value)| *value)
        }
    }

    fn predicate(json: &str) -> StatePredicate {
        serde_json::from_str(json).expect("predicate parses")
    }

    fn fake(values: &[(&'static str, u32)]) -> Fake {
        Fake(
            values
                .iter()
                .map(|(name, value)| {
                    let key = StateKey::parse(name)
                        .or_else(|_| {
                            StoryKey::from_name(name)
                                .map(StateKey::Story)
                                .ok_or_else(|| name.to_string())
                        })
                        .unwrap();
                    (key, *value)
                })
                .collect(),
        )
    }

    #[test]
    fn unknown_story_keys_are_rejected_when_conditions_load() {
        let error = serde_json::from_str::<StatePredicate>(
            r#"{"all":[{"key":"story:NO_SUCH_BIT","op":"eq","value":0}]}"#,
        )
        .expect_err("unknown story keys must fail script loading");
        assert!(error.to_string().contains("NO_SUCH_BIT"));
        let source = r#"{"all":[{"key":"story:STARBASE_AVAILABLE","op":"eq","value":1}]}"#;
        let loaded: StatePredicate = serde_json::from_str(source).unwrap();
        assert_eq!(serde_json::to_string(&loaded).unwrap(), source);
        assert!(evaluate(&loaded, &fake(&[("STARBASE_AVAILABLE", 1)])).held);
    }

    #[test]
    fn known_keys_parse_and_unknown_keys_are_rejected() {
        assert_eq!(
            StateKey::parse("story:MOONBASE_DESTROYED"),
            Ok(StateKey::Story(StoryKey::MOONBASE_DESTROYED))
        );
        assert_eq!(StateKey::parse("sis:fuel"), Ok(StateKey::SisFuel));
        assert!(StateKey::parse("story:NO_SUCH_BIT")
            .unwrap_err()
            .contains("NO_SUCH_BIT"));
        assert!(StateKey::parse("sis:gold").is_err());
        assert!(StateKey::parse("").is_err());
    }

    #[test]
    fn validation_rejects_empty_unknown_and_oversized_conditions() {
        assert!(predicate(r#"{"all":[]}"#).validate().is_err());
        assert!(serde_json::from_str::<StatePredicate>(
            r#"{"all":[{"key":"story:NOPE","op":"eq","value":1}]}"#
        )
        .is_err());
        let wide_bit =
            predicate(r#"{"all":[{"key":"story:MOONBASE_DESTROYED","op":"eq","value":2}]}"#);
        assert!(wide_bit.validate().unwrap_err().contains("maximum 1"));
        let crew = predicate(r#"{"all":[{"key":"sis:crew","op":"ge","value":65536}]}"#);
        assert!(crew.validate().is_err());
        let fine = predicate(r#"{"all":[{"key":"sis:fuel","op":"ge","value":4000000000}]}"#);
        assert!(fine.validate().is_ok());
    }

    #[test]
    fn parsing_rejects_unknown_operators_and_fields() {
        assert!(serde_json::from_str::<StatePredicate>(
            r#"{"all":[{"key":"sis:fuel","op":"gt","value":1}]}"#
        )
        .is_err());
        assert!(serde_json::from_str::<StatePredicate>(
            r#"{"all":[{"key":"sis:fuel","op":"eq","value":1,"extra":2}]}"#
        )
        .is_err());
    }

    #[test]
    fn flight_keys_preserve_unavailable_values_and_validate_widths() {
        for (key, maximum) in [
            ("star:current", 501),
            ("hyper:x", i32::MAX as u32),
            ("hyper:y", i32::MAX as u32),
            ("hyper:stopped", 1),
            ("hyper:ready", 1),
            ("starmap:cursor_x", 9999),
            ("starmap:cursor_y", 9999),
        ] {
            assert_eq!(StateKey::parse(key).unwrap().max_value(), maximum);
            let wanted = StatePredicate {
                all: vec![StateCondition::try_from(RawStateCondition {
                    key: key.into(),
                    op: StateOp::Eq,
                    value: 0,
                })
                .unwrap()],
            };
            assert!(wanted.validate().is_ok());
            assert!(!evaluate(&wanted, &fake(&[])).held);
            let too_wide = StatePredicate {
                all: vec![StateCondition::try_from(RawStateCondition {
                    key: key.into(),
                    op: StateOp::Eq,
                    value: maximum + 1,
                })
                .unwrap()],
            };
            assert!(too_wide.validate().is_err());
        }
    }

    #[test]
    fn hyperspace_ready_requires_live_flight_after_transition() {
        let ui = super::super::ui_observation::UiObservation::default();
        let mut world = empty_view();
        let key = StateKey::parse("hyper:ready").unwrap();
        for (activity, ready, expected) in [
            (4, false, None),
            (515, false, Some(0)),
            (515, true, Some(1)),
            (4, true, None),
        ] {
            world.activity = activity;
            world.hyperspace_ready = ready;
            assert_eq!(
                LiveCampaign {
                    ui: &ui,
                    boss: &BossObservation::default,
                    ending: Default::default(),
                    world: &world,
                    flagship_destroyed: false,
                }
                .read(key),
                expected
            );
        }
    }

    #[test]
    fn stopped_wait_requires_empty_tank_and_observed_zero_velocity() {
        let ui = super::super::ui_observation::UiObservation::default();
        let stopped = predicate(
            r#"{"all":[{"key":"sis:fuel","op":"eq","value":0},{"key":"hyper:stopped","op":"eq","value":1}]}"#,
        );
        stopped.validate().unwrap();
        assert!(!evaluate(&stopped, &fake(&[("sis:fuel", 0)])).held);
        assert!(!evaluate(&stopped, &fake(&[("sis:fuel", 0), ("hyper:stopped", 0)])).held);
        assert!(!evaluate(&stopped, &fake(&[("sis:fuel", 1), ("hyper:stopped", 1)])).held);
        assert!(evaluate(&stopped, &fake(&[("sis:fuel", 0), ("hyper:stopped", 1)])).held);
        assert_eq!(
            LiveCampaign {
                ui: &ui,
                boss: &BossObservation::default,
                ending: Default::default(),
                world: &empty_view(),
                flagship_destroyed: false,
            }
            .read(StateKey::HyperStopped),
            None
        );
    }

    #[test]
    fn every_operator_compares_as_named() {
        let source = fake(&[("sis:fuel", 896)]);
        for (op, value, expected) in [
            ("eq", 896, true),
            ("eq", 895, false),
            ("ne", 895, true),
            ("ne", 896, false),
            ("ge", 896, true),
            ("ge", 897, false),
            ("le", 896, true),
            ("le", 895, false),
        ] {
            let text = format!(r#"{{"all":[{{"key":"sis:fuel","op":"{op}","value":{value}}}]}}"#);
            assert_eq!(
                evaluate(&predicate(&text), &source).held,
                expected,
                "{op} {value}"
            );
        }
    }

    #[test]
    fn an_unavailable_value_never_compares_as_zero() {
        let wants_zero =
            predicate(r#"{"all":[{"key":"story:STARBASE_AVAILABLE","op":"eq","value":0}]}"#);
        let evaluation = evaluate(&wants_zero, &fake(&[]));
        assert!(!evaluation.held);
        assert_eq!(
            evaluation.observed,
            vec![("story:STARBASE_AVAILABLE".into(), None)]
        );
        assert!(evaluation
            .label("state_verified")
            .ends_with("story:STARBASE_AVAILABLE=unavailable"));
        assert!(evaluate(&wants_zero, &fake(&[("STARBASE_AVAILABLE", 0)])).held);
    }

    #[test]
    fn a_mismatch_reports_every_actual_value_and_what_was_wanted() {
        let both = predicate(
            r#"{"all":[{"key":"sis:fuel","op":"eq","value":896},{"key":"sis:ru","op":"ge","value":2500}]}"#,
        );
        let evaluation = evaluate(&both, &fake(&[("sis:fuel", 900), ("sis:ru", 2500)]));
        assert!(!evaluation.held);
        assert_eq!(
            evaluation.failure_label("state_mismatch", &both),
            "state_mismatch|sis:fuel=900|sis:ru=2500|want:sis:fuel:eq:896|want:sis:ru:ge:2500"
        );
    }

    #[test]
    fn the_flagship_destroyed_flag_is_a_zero_or_one_key() {
        assert_eq!(
            StateKey::parse("game:flagship_destroyed"),
            Ok(StateKey::FlagshipDestroyed)
        );
        let two = predicate(r#"{"all":[{"key":"game:flagship_destroyed","op":"eq","value":2}]}"#);
        assert!(two.validate().is_err());
        let wanted =
            predicate(r#"{"all":[{"key":"game:flagship_destroyed","op":"eq","value":1}]}"#);
        assert!(wanted.validate().is_ok());
        assert!(!evaluate(&wanted, &fake(&[("game:flagship_destroyed", 0)])).held);
        assert!(evaluate(&wanted, &fake(&[("game:flagship_destroyed", 1)])).held);
    }

    #[test]
    fn a_dead_flagship_crew_word_is_preserved() {
        let dead = predicate(r#"{"all":[{"key":"sis:crew","op":"eq","value":65535}]}"#);
        assert!(evaluate(&dead, &fake(&[("sis:crew", 0xffff)])).held);
    }

    #[test]
    fn retained_labels_prove_only_the_predicate_they_were_recorded_for() {
        let wanted = predicate(
            r#"{"all":[{"key":"story:STARBASE_AVAILABLE","op":"eq","value":1},{"key":"sis:fuel","op":"ge","value":896}]}"#,
        );
        let good = "state_verified|story:STARBASE_AVAILABLE=1|sis:fuel=896";
        assert!(label_satisfies(good, "state_verified", &wanted));
        assert!(!label_satisfies(good, "state_reached", &wanted));
        assert!(!label_satisfies(
            "state_verified|story:STARBASE_AVAILABLE=0|sis:fuel=896",
            "state_verified",
            &wanted
        ));
        assert!(!label_satisfies(
            "state_verified|story:STARBASE_AVAILABLE=1|sis:fuel=unavailable",
            "state_verified",
            &wanted
        ));
        assert!(!label_satisfies(
            "state_verified|story:STARBASE_AVAILABLE=1",
            "state_verified",
            &wanted
        ));
        assert!(!label_satisfies(
            "state_verified|sis:fuel=896|story:STARBASE_AVAILABLE=1",
            "state_verified",
            &wanted
        ));
    }
}
