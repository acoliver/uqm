//! Plain descriptor inputs; legacy resource pointer construction stays in the engine.

use crate::battle::{record::*, views::*, Race, RaceDesc, RaceState};
use crate::graphics::geometry::Point;
use std::ffi::CStr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaceResources {
    pub strings: Option<&'static CStr>,
    pub icons: Option<&'static CStr>,
    pub melee_icon: Option<&'static CStr>,
    pub ship: [Option<&'static CStr>; 3],
    pub weapon: [Option<&'static CStr>; 3],
    pub special: [Option<&'static CStr>; 3],
    pub captain: Option<&'static CStr>,
    pub victory: Option<&'static CStr>,
    pub sounds: Option<&'static CStr>,
}

impl RaceResources {
    pub const EMPTY: Self = Self {
        strings: None,
        icons: None,
        melee_icon: None,
        ship: [None; 3],
        weapon: [None; 3],
        special: [None; 3],
        captain: None,
        victory: None,
        sounds: None,
    };
}

#[derive(Clone, Copy, Debug)]
pub struct RaceTemplate {
    pub info: Info,
    pub characteristics: CharacteristicRecord,
    pub intelligence: Intelligence,
    pub fleet_strength: u16,
    pub fleet_location: Point,
    pub resources: RaceResources,
    pub state: RaceState,
}

impl Default for RaceTemplate {
    fn default() -> Self {
        Self {
            info: Info::default(),
            characteristics: RaceDesc::empty().raw.characteristics,
            intelligence: Intelligence::default(),
            fleet_strength: 0,
            fleet_location: Point { x: 0, y: 0 },
            resources: RaceResources::default(),
            state: RaceState::None,
        }
    }
}

impl RaceTemplate {
    pub fn descriptor(self, race: &'static Race) -> RaceDesc {
        let mut raw = RaceDesc::empty().raw;
        RaceStats::apply(
            &mut raw,
            RaceStats {
                ship_info: self.info,
                characteristics: self.characteristics,
                intelligence: self.intelligence,
                state: self.state,
            },
        );
        raw.fleet.strength = self.fleet_strength;
        raw.fleet.known_loc = self.fleet_location;
        raw.race = Some(race);
        raw.resources = self.resources;
        RaceDesc::from_storage(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static RACE: Race = Race {
        descriptor: |_| unreachable!(),
        preprocess: None,
        postprocess: None,
        init_weapon: None,
        intelligence: None,
        uninit: None,
    };

    #[test]
    fn templates_supply_typed_resource_keys_that_survive_the_legacy_record() {
        let resources = RaceResources {
            strings: Some(c"race.text"),
            icons: Some(c"race.icons"),
            melee_icon: Some(c"race.meleeicons"),
            ship: [Some(c"race.ship.large"), Some(c"race.ship.medium"), None],
            weapon: [Some(c"race.weapon"), None, None],
            special: [None, Some(c"race.special.medium"), None],
            captain: Some(c"race.captain"),
            victory: Some(c"race.ditty"),
            sounds: Some(c"race.sounds"),
        };
        for expected in [resources, RaceResources::default()] {
            let descriptor = RaceTemplate {
                resources: expected,
                ..RaceTemplate::default()
            }
            .descriptor(&RACE);
            let descriptor = RaceDesc::from_storage(Box::new(descriptor.into_legacy()));
            assert_eq!(descriptor.raw.resources, expected);
        }
    }
}
