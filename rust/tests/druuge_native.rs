#![forbid(unsafe_code)]
#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;
use battle::*;

#[path = "support/special_hooks.rs"]
mod special_hooks;
use uqm_engine::battle::ai_constants::{
    ENEMY_SHIP_INDEX, FIRES_FORE, IGNORE_SIMILAR, MOVEMENT_STATE_PURSUE, SPECIAL, WEAPON,
};
use uqm_engine::battle::flags::SHIP_AT_MAX_SPEED;
use uqm_engine::battle::Concern;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::species::species_id::SPECIES_ID_DRUUGE_ID;

use battle::Battle as Battlefield;

#[test]
fn descriptor_matches_druuge_c_data() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(8);
        {
            let d = descriptor(SPECIES_ID_DRUUGE_ID);
            assert_eq!(d.stats.ship_info.ship_flags, FIRES_FORE as u16);
            assert_eq!(
                (
                    d.stats.ship_info.ship_cost,
                    d.stats.ship_info.crew_level,
                    d.stats.ship_info.max_crew
                ),
                (17, 14, 14)
            );
            assert_eq!(
                (d.stats.ship_info.energy_level, d.stats.ship_info.max_energy),
                (32, 32)
            );
            assert_eq!(d.resources.strings.unwrap(), c"ship.druuge.text");
            assert_eq!(d.resources.icons.unwrap(), c"ship.druuge.icons");
            assert_eq!(d.resources.melee_icon.unwrap(), c"ship.druuge.meleeicons");
            assert_eq!(d.fleet.strength, 254);
            assert_eq!((d.fleet.known_loc.x, d.fleet.known_loc.y), (9500, 2792));
            let c = d.stats.characteristics;
            assert_eq!(
                (c.max_thrust, c.thrust_increment, c.energy_regeneration),
                (20, 2, 1)
            );
            assert_eq!(
                (c.weapon_energy_cost, c.special_energy_cost, c.energy_wait),
                (4, 16, 50)
            );
            assert_eq!(
                (
                    c.turn_wait,
                    c.thrust_wait,
                    c.weapon_wait,
                    c.special_wait,
                    c.ship_mass
                ),
                (4, 1, 10, 30, 5)
            );
            assert_eq!(d.stats.intelligence.weapon_range, 2400);
            assert!(!d.callbacks()[1].is_empty() && !d.callbacks()[2].is_empty());
            assert!(!d.callbacks()[3].is_empty() && !d.callbacks()[4].is_empty());
            for (i, size) in ["large", "medium", "small"].iter().enumerate() {
                assert_eq!(
                    d.resources.ship[i].unwrap().to_str().unwrap(),
                    format!("ship.druuge.graphics.mauler.{size}")
                );
                assert_eq!(
                    d.resources.weapon[i].unwrap().to_str().unwrap(),
                    format!("ship.druuge.graphics.cannon.{size}")
                );
                assert!(d.resources.special[i].is_none());
            }
        }
    })
}

#[test]
fn cannon_launch_uses_mass_driver_missile_parameters() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(8);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_DRUUGE_ID, 0);
            ship.ship_mut().state.facing = 5;
            ship.element_mut().state.next.location = Point { x: 100, y: 200 };
            let slots = ship.weapon(1);
            let out = [slots[0].expect("allocated weapon")];
            let missile = out[0];
            assert_eq!(battle::get(missile).state.life, 20);
            assert_eq!(battle::get(missile).state.hits, 4);
            assert_eq!(battle::get(missile).state.mass, 6);
            assert_eq!(battle::get(missile).state.thrust, 6);
            assert_ne!(battle::get(missile).state.flags & IGNORE_SIMILAR as u16, 0);
            battle_context::dispose(out[0]);
        }
    })
}

#[test]
fn furnace_burns_one_crew_and_adds_sixteen_energy_at_boundaries() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(8);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_DRUUGE_ID, 0);
            battle::get_mut(ship.id).state.hits = 2;
            ship.descriptor_mut().stats.ship_info.energy_level = 15;
            ship.ship_mut().state.status = SPECIAL as u16;
            battle_context::observe();
            battle_context::events();
            ship.preprocess();
            assert_eq!(special_hooks::count(&battle_context::events(), "druuge"), 1);
            assert_eq!(battle::get(ship.id).state.hits, 1);
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 31);
            assert_eq!(ship.ship_mut().state.special_counter, 30);

            ship.descriptor_mut().stats.ship_info.energy_level = 32;
            ship.ship_mut().state.status = SPECIAL as u16;
            ship.ship_mut().state.special_counter = 0;
            ship.preprocess();
            // Full energy ends the burn before it starts, so nothing activates.
            assert_eq!(special_hooks::count(&battle_context::events(), "druuge"), 0);
            assert_eq!(battle::get(ship.id).state.hits, 1);
            assert_eq!(ship.ship_mut().state.status & SPECIAL as u16, 0);
        }
    })
}

#[test]
fn intelligence_selects_pursuit_and_furnace_for_weapon_energy_shortfall() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(8);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_DRUUGE_ID, 0);
            let enemy = Ship::bare(&_battle, SPECIES_ID_DRUUGE_ID, 1);
            ship.descriptor_mut().stats.ship_info.energy_level = 3;
            ship.element_mut().state.hits = 14;
            battle::get_mut(ship.id).state.thrust = 0;
            let mut concerns: [Concern; 4] = [Concern::default(); 4];
            concerns[ENEMY_SHIP_INDEX as usize].object = Some(enemy.id);
            concerns[ENEMY_SHIP_INDEX as usize].which_turn = 10;
            ship.think(ship.id, &mut concerns, 0);
            assert_eq!(
                concerns[ENEMY_SHIP_INDEX as usize].movement,
                MOVEMENT_STATE_PURSUE
            );
            assert_eq!(battle::get(ship.id).state.thrust, 11);
            assert_ne!(ship.ship_mut().state.input & (WEAPON | SPECIAL) as u8, 0);
            assert_eq!(ship.ship_mut().state.input & SPECIAL as u8, SPECIAL as u8);
        }
    })
}

#[test]
fn cannon_recoil_is_applied_only_on_the_firing_frame_and_caps_speed() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(8);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_DRUUGE_ID, 0);
            ship.ship_mut().state.facing = 4;
            ship.ship_mut().state.status = (WEAPON | SHIP_AT_MAX_SPEED) as u16;
            ship.ship_mut().state.weapon_counter = 9;
            ship.postprocess();
            let (velocity_x, velocity_y) =
                (ship.element_mut().state.velocity).get_current_components();
            let (mut dx, mut dy) = (velocity_x as i16, velocity_y as i16);
            assert_eq!((dx, dy), (0, 0));
            ship.ship_mut().state.weapon_counter = 10;
            ship.postprocess();
            {
                let (velocity_x, velocity_y) =
                    (ship.element_mut().state.velocity).get_current_components();
                (dx, dy) = (velocity_x as i16, velocity_y as i16);
            };
            assert_eq!((dx, dy), (-768, 0));
            assert_eq!(ship.ship_mut().state.status & SHIP_AT_MAX_SPEED as u16, 0);
            for _ in 0..5 {
                ship.postprocess();
            }
            {
                let (velocity_x, velocity_y) =
                    (ship.element_mut().state.velocity).get_current_components();
                (dx, dy) = (velocity_x as i16, velocity_y as i16);
            };
            assert_eq!((dx, dy), (-3072, 0));
        }
    })
}
