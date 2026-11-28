//! Per-body scan masks for the selected solar-system location.

use crate::planets::solar_system::SolarSystem;
use uqm_engine::world::planet_info::{PlanetInfoManager, ScanRetrieveMask};
use uqm_engine::World;

pub fn get_planet_info(world: &mut World, solar: &mut SolarSystem) {
    let (star, planet, moon) = solar.selected_location().persistence_key();
    let moons = solar
        .sys
        .planets
        .each_ref()
        .map(|planet| planet.num_planets);
    let mut manager = PlanetInfoManager::new(&mut world.files);
    // Preserve the empty-mask policy for absent or unreadable external planet data.
    solar.sys.info.planet_info.scan_retrieve_mask = manager
        .get_planet_info(
            usize::from(star),
            usize::from(planet),
            usize::from(moon),
            &moons[..usize::from(solar.sys.sun.num_planets)],
        )
        .unwrap_or_default()
        .to_array();
}

pub fn put_planet_info(
    world: &mut World,
    solar: &SolarSystem,
) -> Result<(), uqm_engine::world::state_file::StateFileError> {
    let (star, planet, moon) = solar.selected_location().persistence_key();
    let moons = solar
        .sys
        .planets
        .each_ref()
        .map(|planet| planet.num_planets);
    let mut manager = PlanetInfoManager::new(&mut world.files);
    let mask = ScanRetrieveMask::from_array(&solar.sys.info.planet_info.scan_retrieve_mask);
    manager.put_planet_info(
        usize::from(star),
        usize::from(planet),
        usize::from(moon),
        &mask,
        &moons[..usize::from(solar.sys.sun.num_planets)],
    )
}

/// Clear the campaign dirty marker only after this body's masks are durable.
pub fn persist_dirty(
    world: &mut World,
    solar: &SolarSystem,
) -> Result<(), uqm_engine::world::state_file::StateFileError> {
    if world.story_state(uqm_engine::StoryKey::PLANETARY_CHANGE) != 0 {
        put_planet_info(world, solar)?;
        world.set_story_state(uqm_engine::StoryKey::PLANETARY_CHANGE, 0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{
        world::{generation::Body, StarId},
        World,
    };

    #[test]
    fn failed_mask_write_retains_dirty_body_for_a_repaired_retry() {
        use uqm_engine::{
            world::state_file::{StateFileError, STARINFO_FILE},
            StoryKey,
        };
        let mut world = World::new();
        world.set_catalog(std::borrow::Cow::Borrowed(
            &crate::planets::tables::STARMAP_ARRAY,
        ));
        world.reset_game_data();
        let mut solar = SolarSystem::new(&world, StarId(82));
        solar.sys.sun.num_planets = 3;
        solar.sys.planets[2].num_planets = 2;
        solar.enter_inner(2);
        solar.enter_orbit(Body::Moon { planet: 2, moon: 1 });
        let masks = [1 << 31, 1, 1 << 9];
        solar.sys.info.planet_info.scan_retrieve_mask = masks;
        world.set_story_state(StoryKey::PLANETARY_CHANGE, 1);
        world.files.replace(STARINFO_FILE, &[0]);
        assert_eq!(
            persist_dirty(&mut world, &solar),
            Err(StateFileError::ReadOutOfBounds)
        );
        assert_eq!(world.files.contents(STARINFO_FILE), [0]);
        assert_eq!(world.story_state(StoryKey::PLANETARY_CHANGE), 1);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, masks);
        let stars = world.catalog().len();
        PlanetInfoManager::new(&mut world.files)
            .init_planet_info(stars)
            .unwrap();
        // The visit's identity survives a later campaign selection change.
        world.current_star = Some(StarId(99));
        persist_dirty(&mut world, &solar).unwrap();
        assert_eq!(world.story_state(StoryKey::PLANETARY_CHANGE), 0);
        solar.sys.info.planet_info.scan_retrieve_mask = [0; 3];
        get_planet_info(&mut world, &mut solar);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, masks);
        solar.finish_orbit();
        solar.enter_orbit(Body::Planet(2));
        get_planet_info(&mut world, &mut solar);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, [0; 3]);
    }

    #[test]
    fn selected_body_masks_and_key_ignore_the_campaigns_later_star_selection() {
        let mut world = World::new();
        world.set_catalog(std::borrow::Cow::Borrowed(
            &crate::planets::tables::STARMAP_ARRAY,
        ));
        let stars = world.catalog().len();
        PlanetInfoManager::new(&mut world.files)
            .init_planet_info(stars)
            .unwrap();
        let mut solar = SolarSystem::new(&world, StarId(82));
        solar.sys.sun.num_planets = 3;
        solar.sys.planets[2].num_planets = 2;
        solar.enter_inner(2);
        solar.enter_orbit(Body::Moon { planet: 2, moon: 1 });
        world.current_star = Some(StarId(99));
        assert_eq!(solar.selected_location().node_key(31), (82, 2, 2, 31));
        let masks = [u32::MAX, 1 << 31, 0x1234_5678];
        solar.sys.info.planet_info.scan_retrieve_mask = masks;
        put_planet_info(&mut world, &solar).unwrap();
        solar.sys.info.planet_info.scan_retrieve_mask = [0; 3];
        get_planet_info(&mut world, &mut solar);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, masks);
        solar.enter_orbit(Body::Planet(2));
        get_planet_info(&mut world, &mut solar);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, [0; 3]);
        solar.enter_orbit(Body::Moon { planet: 2, moon: 1 });
        get_planet_info(&mut world, &mut solar);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, masks);
    }
}
