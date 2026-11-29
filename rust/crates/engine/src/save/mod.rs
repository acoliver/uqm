//! Map explicitly borrowed campaign owners to and from decoded save sections.

mod activity;
pub use activity::{START_ENCOUNTER, START_INTERPLANETARY};
pub mod events;
pub mod global;
pub mod groups;
pub mod hyper_save;
pub mod ip_group_save;
pub mod location;
pub mod queues;
pub mod slots;
pub mod statefiles;
pub mod summary;

use super::battle::schema::GameRecord as CGameState;
use super::world::story::GameStateOwnerError;
use super::world::story::StoryState;
pub use events::EventError;
use std::fmt;
use uqm_save::{EventEntry, GlobalState, GAME_STATE_BYTES};

/// The sections of a save that this module owns, as read from the live game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSections {
    pub global: GlobalState,
    pub game_state: [u8; GAME_STATE_BYTES],
    pub events: Vec<EventEntry>,
}

/// What a restore leaves for the caller to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restored {
    /// The activity the save was made in (`NextActivity` in `LoadGame`).
    /// The live `current_activity` is unchanged.
    pub next_activity: u16,
}

/// Why the runtime sections could not be captured or restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeError {
    Events(EventError),
    GameState(GameStateOwnerError),
    StateFiles(statefiles::StateSectionError),
    Queues(queues::QueueError),
    Groups(groups::GroupError),
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Events(error) => write!(f, "event queue: {error}"),
            Self::GameState(error) => write!(f, "game state: {error}"),
            Self::StateFiles(error) => write!(f, "state files: {error}"),
            Self::Queues(error) => write!(f, "ship queues: {error}"),
            Self::Groups(error) => write!(f, "group queues: {error}"),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<EventError> for RuntimeError {
    fn from(error: EventError) -> Self {
        Self::Events(error)
    }
}

impl From<queues::QueueError> for RuntimeError {
    fn from(error: queues::QueueError) -> Self {
        Self::Queues(error)
    }
}

impl From<groups::GroupError> for RuntimeError {
    fn from(error: groups::GroupError) -> Self {
        Self::Groups(error)
    }
}

impl From<GameStateOwnerError> for RuntimeError {
    fn from(error: GameStateOwnerError) -> Self {
        Self::GameState(error)
    }
}

/// Read "GlSt" from `game`, "GmSt" from the Rust game-state singleton (the
/// owner of those bits; the array in `game` is only a shadow) and "Evts" from
/// the clock's event queue.
pub fn capture_runtime(
    game: &CGameState,
    activity: u16,
    story: &Option<StoryState>,
    clock: &super::clock::CampaignCalendar,
) -> Result<RuntimeSections, RuntimeError> {
    Ok(RuntimeSections {
        global: global::capture_global_state(game, &clock.phase, activity),
        game_state: story
            .as_ref()
            .ok_or(GameStateOwnerError::NotInitialized)?
            .packed(),
        events: events::capture_events(clock)?,
    })
}

/// Make the live game hold the given sections.
///
/// Everything that can be rejected is checked before anything changes, and the
/// one remaining fallible step, replacing the game-state singleton, runs
/// before the first write to `game`. The singleton owns all story-state bits.
pub fn restore_runtime(
    game: &mut CGameState,
    story: &mut Option<StoryState>,
    global: &GlobalState,
    game_state: &[u8; GAME_STATE_BYTES],
    events: &[EventEntry],
    clock: &mut super::clock::CampaignCalendar,
) -> Result<Restored, RuntimeError> {
    events::validate_restore(events)?;
    *story = Some(StoryState::from_bytes(game_state));

    events::install_events(clock, events);
    Ok(Restored {
        next_activity: global::apply_global_state(game, &mut clock.phase, global),
    })
}

/// The campaign owners that preparing a save normalizes in place: location
/// fields, story flags, scan masks and group state files, and departed
/// interplanetary groups. A failed save puts them back.
pub struct Preparation {
    game: CGameState,
    story: Option<StoryState>,
    files: super::world::state_file::StateFileManager,
    ip_groups: crate::collections::pool::OrderedPool<super::world::queues::IpGroup, 32>,
    last_encounter_group: u8,
}

impl Preparation {
    /// Record the owners before a save prepares them.
    pub fn take(world: &super::World) -> Self {
        Self {
            game: world.data.game,
            story: world.story.clone(),
            files: world.files.clone(),
            ip_groups: world.queues.ip_groups.clone(),
            last_encounter_group: world.last_encounter_group,
        }
    }

    /// Undo a save's preparation after its capture or its write failed.
    pub fn reinstate(self, world: &mut super::World) {
        world.data.game = self.game;
        world.story = self.story;
        world.files = self.files;
        world.queues.ip_groups = self.ip_groups;
        world.last_encounter_group = self.last_encounter_group;
    }
}

/// Session-derived save fields prepared by the active mode.
pub struct SessionView {
    pub solar: summary::SessionSummary,
    pub star: uqm_save::StarDesc,
    pub position: location::SavedPosition,
}

/// Capture the campaign with the session's saved position, then clear the live
/// orbit marker as a completed save does.
pub fn snapshot(
    world: &mut super::World,
    view: SessionView,
    name: &[u8],
) -> anyhow::Result<uqm_save::SaveFile> {
    let summary = summary::capture_summary(
        world.activity(),
        &world.data.flagship,
        &world.clock,
        world.built_ships_ref(),
        &world.story,
        view.solar,
        name,
    )?;
    let mut saved = world.data.game;
    view.position.overlay(&mut saved);
    let runtime = capture_runtime(&saved, world.activity(), &world.story, &world.clock)?;
    world.data.game.in_orbit = 0;
    let queues = queues::capture_queues_for_activity(world)?;
    let groups = groups::capture_groups(world)?;
    let files = statefiles::capture_state_files(&world.data.game, &world.story, &world.files)?;
    Ok(uqm_save::SaveFile {
        summary,
        global: runtime.global,
        game_state: runtime.game_state,
        race_queue: queues.race_queue,
        ip_group_queue: groups.ip_group_queue,
        npc_ship_queue: queues.npc_ship_queue,
        ship_queue: queues.ship_queue,
        events: runtime.events,
        encounters: groups.encounters,
        scan: files.scan,
        canned_nodes: files.canned_nodes,
        group_list: files.group_list,
        battle_groups: files.battle_groups,
        star: view.star,
    })
}

enum StateFiles {
    Sections,
    Legacy {
        images: [Vec<u8>; 3],
        battle_group_ref: u32,
    },
}

/// Restore the save while retaining the activity of the running load menu.
pub fn apply(save: uqm_save::SaveFile, world: &mut super::World) -> anyhow::Result<u16> {
    apply_with_files(save, world, StateFiles::Sections)
}

/// Legacy saves carry complete working images instead of state-file sections.
pub fn apply_legacy(
    save: uqm_save::SaveFile,
    world: &mut super::World,
    images: [Vec<u8>; 3],
    battle_group_ref: u32,
) -> anyhow::Result<u16> {
    apply_with_files(
        save,
        world,
        StateFiles::Legacy {
            images,
            battle_group_ref,
        },
    )
}

/// Restore `save` as one transaction: every section is checked against the
/// live campaign before the first owner changes, so a rejected save leaves the
/// story, calendar, records, queues, groups, files, flagship and random stream
/// as they were. Captain names are drawn only while installing.
fn apply_with_files(
    save: uqm_save::SaveFile,
    world: &mut super::World,
    files: StateFiles,
) -> anyhow::Result<u16> {
    let queues = queues::QueueSections {
        race_queue: save.race_queue,
        npc_ship_queue: save.npc_ship_queue,
        ship_queue: save.ship_queue,
    };
    let groups = groups::GroupSections {
        ip_group_queue: save.ip_group_queue,
        encounters: save.encounters,
    };
    let sections = statefiles::StateFileSections {
        scan: save.scan,
        canned_nodes: save.canned_nodes,
        group_list: save.group_list,
        battle_groups: save.battle_groups,
    };
    events::validate_restore(&save.events).map_err(RuntimeError::from)?;
    queues::validate_restore(world, &queues)?;
    groups::validate_restore(world, &groups)?;
    if matches!(files, StateFiles::Sections) {
        statefiles::validate_restore(&save.game_state, &sections)
            .map_err(RuntimeError::StateFiles)?;
    }

    // Nothing below can reject the save.
    let checked = |section: &str, error: RuntimeError| -> ! {
        panic!("checked restore rejected its {section} section: {error}")
    };
    let restored = restore_runtime(
        &mut world.data.game,
        &mut world.story,
        &save.global,
        &save.game_state,
        &save.events,
        &mut world.clock,
    )
    .unwrap_or_else(|error| checked("runtime", error));
    queues::restore_queues(world, &queues).unwrap_or_else(|error| checked("queue", error.into()));
    groups::restore_loaded_groups(world, &groups)
        .unwrap_or_else(|error| checked("group", error.into()));
    match files {
        StateFiles::Sections => statefiles::restore_state_files(
            &mut world.data.game,
            &mut world.story,
            &mut world.files,
            &sections,
        )
        .unwrap_or_else(|error| checked("state-file", error)),
        StateFiles::Legacy {
            images,
            battle_group_ref,
        } => {
            world.files.canned_nodes.clear();
            for (index, image) in [0, 2, 1].into_iter().zip(&images) {
                world.files.replace(index, image);
            }
            world.data.game.battle_group_ref = battle_group_ref;
        }
    }
    world.data.flagship = (&save.summary.sis).into();
    Ok(restored.next_activity)
}
