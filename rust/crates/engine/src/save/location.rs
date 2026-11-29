//! Apply prepared solar location and scan data to the supplied campaign.

use super::super::world::planet_info::{PlanetInfoManager, ScanRetrieveMask};
use super::super::world::state_file::StateFileError;
use super::super::world::story::GameStateOwnerError;
use super::super::{StoryKey, World};
use super::summary::SolarError;
use crate::graphics::geometry::Point;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LocationError {
    Solar(SolarError),
    FrameIndexOverflow,
    OrbitOutsideInnerSystem,
    IpPlanetNotSet,
    PlanetCountOutOfRange { found: u8 },
    Owners(GameStateOwnerError),
    PlanetInfo(StateFileError),
}

impl fmt::Display for LocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for LocationError {}

impl From<SolarError> for LocationError {
    fn from(error: SolarError) -> Self {
        Self::Solar(error)
    }
}

pub struct OrbitLocation {
    pub in_orbit: u8,
    pub star_index: usize,
    pub planet: usize,
    /// Zero for the planet, otherwise the moon's index plus one.
    pub moon: usize,
    pub scan: ScanRetrieveMask,
    pub planet_count: u8,
    pub moon_counts: [u8; 16],
}

/// Where a save records the flagship when that differs from the live record.
/// The live record keeps its own position; only the captured copy changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SavedPosition {
    pub in_orbit: Option<u8>,
    pub ip_location: Option<Point>,
}

impl SavedPosition {
    /// Apply the saved position to a copy of the live record for capture.
    pub fn overlay(self, game: &mut crate::battle::schema::GameRecord) {
        if let Some(in_orbit) = self.in_orbit {
            game.in_orbit = in_orbit;
        }
        if let Some(location) = self.ip_location {
            game.ip_location = location;
        }
    }
}

pub enum SolarLocation {
    NonOrbital {
        ship_facing: u16,
        inner: Option<(u8, Point)>,
    },
    Orbit(OrbitLocation),
}

/// Record the solar location in the campaign: facing, planet, and the scan
/// masks of the orbited body. The returned position is what the save records
/// for the orbit marker and interplanetary location.
pub fn apply_solar_location(
    world: &mut World,
    location: SolarLocation,
) -> Result<SavedPosition, LocationError> {
    match location {
        SolarLocation::NonOrbital { ship_facing, inner } => {
            let game = &mut world.data.game;
            game.ship_facing = ship_facing;
            game.ip_planet = inner.map_or(0, |(ip_planet, _)| ip_planet);
            Ok(SavedPosition {
                in_orbit: Some(0),
                ip_location: inner.map(|(_, location)| location),
            })
        }
        SolarLocation::Orbit(orbit) => {
            if world.data.game.ip_planet == 0 {
                return Err(LocationError::IpPlanetNotSet);
            }
            let bits = world
                .story
                .as_mut()
                .ok_or(LocationError::Owners(GameStateOwnerError::NotInitialized))?;
            let key = StoryKey::PLANETARY_CHANGE;
            if bits.get(key) != 0 {
                let planets = usize::from(orbit.planet_count);
                if planets > orbit.moon_counts.len() {
                    return Err(LocationError::PlanetCountOutOfRange {
                        found: orbit.planet_count,
                    });
                }
                PlanetInfoManager::new(&mut world.files)
                    .put_planet_info(
                        orbit.star_index,
                        orbit.planet,
                        orbit.moon,
                        &orbit.scan,
                        &orbit.moon_counts[..planets],
                    )
                    .map_err(LocationError::PlanetInfo)?;
                bits.set(key, 0);
            }
            Ok(SavedPosition {
                in_orbit: Some(orbit.in_orbit),
                ip_location: None,
            })
        }
    }
}
