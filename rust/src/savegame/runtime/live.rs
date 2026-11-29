//! Live save capture over the supplied campaign, kernel and optional solar visit.

use super::location::{self, LocationError};
use super::solar::{GameStrings, SolarSummary, SolarSystemOwner};
use super::star::{self, StarError};
use crate::savegame::types::{SaveFile, StarDesc};
use std::fmt;
use uqm_engine::save::location::SavedPosition;
use uqm_engine::save::{snapshot, SessionView};
use uqm_engine::world::generation::SolarSnapshot;
use uqm_engine::{Kernel, World};

/// `GAME_STRING (index)` over the loaded `GameStrings` table.
struct LiveGameStrings<'a>(&'a Kernel);

impl GameStrings for LiveGameStrings<'_> {
    fn game_string(&self, index: u16) -> Vec<u8> {
        let table = self.0.game_text_table();
        table
            .text(usize::from(index) % table.len())
            .unwrap_or_else(|| panic!("GAME_STRING ({index}) has no text"))
            .to_bytes()
            .to_vec()
    }
}

/// Supply the active solar session to the owned engine snapshot.
///
/// Capture the running game for a save, on the game thread.
pub fn capture_prepared(
    world: &mut World,
    kernel: &Kernel,
    star: StarDesc,
    position: SavedPosition,
    name: &[u8],
    state: Option<SolarSnapshot>,
) -> anyhow::Result<SaveFile> {
    let strings = LiveGameStrings(kernel);
    let solar = SolarSummary::new(
        state,
        state.map(|solar| solar.generator_index),
        world.data.flagship.planet_name,
        &strings,
    );
    if world.story.is_none() {
        return Err(uqm_engine::world::story::GameStateOwnerError::NotInitialized.into());
    }
    let solar = solar.prepare_summary(
        world.activity(),
        world.story_state(uqm_engine::StoryKey::GLOBAL_FLAGS_AND_DATA) == u32::from(u8::MAX),
    )?;
    snapshot(
        world,
        SessionView {
            solar,
            star,
            position,
        },
        name,
    )
}

/// The selected star record for the supplied campaign's save.
pub fn capture_live_star(world: &World) -> Result<StarDesc, StarError> {
    star::capture_star(world.catalog(), world.current_star.map(|star| star.0))
}

/// Why the live solar-system location could not be prepared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveLocationError {
    /// `CurStarDescPtr` is not an entry of the star catalog.
    Star(StarError),
    Location(LocationError),
}

impl fmt::Display for LiveLocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Star(error) => write!(f, "star: {error}"),
            Self::Location(error) => write!(f, "solar location: {error}"),
        }
    }
}

impl std::error::Error for LiveLocationError {}

pub fn prepare_live_solar_location(
    world: &mut World,
    solar: &SolarSnapshot,
) -> Result<SavedPosition, LiveLocationError> {
    let location = location::prepare_solar_location(&world.data.game, solar)
        .map_err(LiveLocationError::Location)?;
    uqm_engine::save::location::apply_solar_location(world, location)
        .map_err(LiveLocationError::Location)
}
