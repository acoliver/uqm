//! Exercise the Androsynth entry point and registered callbacks against the linked engine.
#![forbid(unsafe_code)]

#[path = "support/battle_context.rs"]
mod battle_context;

#[path = "support/battle.rs"]
mod battle;
use crate::battle_context::random;
use crate::battle_context::seed_random;
use battle::{Battle, Object, Ship};
use std::ffi::CStr;
use uqm_engine::battle::ai_constants::{
    CREW_OBJECT_INDEX, ENEMY_SHIP_INDEX, ENEMY_WEAPON_INDEX, FIRES_FORE, IGNORE_SIMILAR, LEFT,
    MOVEMENT_STATE_AVOID, MOVEMENT_STATE_ENTICE, MOVEMENT_STATE_PURSUE, RIGHT, SEEKING_WEAPON,
    SPECIAL, THRUST, WEAPON,
};
use uqm_engine::battle::flags::{
    CHANGING, CREW_OBJECT, FINITE_LIFE, SHIP_AT_MAX_SPEED, SHIP_BEYOND_MAX_SPEED,
};
use uqm_engine::battle::Concern;
use uqm_engine::battle::STAMP_PRIMITIVE;
use uqm_engine::battle::{Cx, ElementId, RaceState};
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::arctan;
use uqm_engine::math::battle_types::HALF_CIRCLE;
use uqm_engine::math::velocity::VelocityDesc;
use uqm_engine::species::species_id::SPECIES_ID_ANDROSYNTH_ID;

fn original_collision(_: &mut Cx<'_>, _: ElementId, _: &mut Point, _: ElementId, _: &mut Point) {}

fn address(func: Option<uqm_engine::battle::CollisionHook>) -> Option<&'static str> {
    func.map(|f| f.id)
}

fn velocity_fields(v: &VelocityDesc) -> [i32; 9] {
    [
        v.travel_angle.into(),
        v.vector.width.into(),
        v.vector.height.into(),
        v.fract.width.into(),
        v.fract.height.into(),
        v.error.width.into(),
        v.error.height.into(),
        v.incr.width.into(),
        v.incr.height.into(),
    ]
}

fn velocity_toward(speed: i16, facing: u16) -> [i32; 9] {
    {
        let mut v: VelocityDesc = VelocityDesc::new();
        uqm_modes::battle::velocity::set_velocity_vector(&mut v, speed, facing);
        velocity_fields(&v)
    }
}

fn make_byte(lo: u8, hi: u8) -> u8 {
    (hi << 4) | lo
}

#[test]
fn descriptor_matches_the_c_race_data() {
    battle_context::run(|_| {
        {
            let desc = battle::descriptor(SPECIES_ID_ANDROSYNTH_ID);
            assert!(std::ptr::eq(
                desc.race.unwrap(),
                uqm_content::ships::races::race(uqm_engine::species::Species::Androsynth)
            ));
            assert_eq!(
                desc.stats.ship_info.ship_flags,
                (FIRES_FORE | SEEKING_WEAPON) as u16
            );
            assert_eq!(desc.stats.ship_info.ship_cost, 15);
            assert_eq!(desc.stats.ship_info.crew_level, 20);
            assert_eq!(desc.stats.ship_info.max_crew, 20);
            assert_eq!(desc.stats.ship_info.energy_level, 24);
            assert_eq!(desc.stats.ship_info.max_energy, 24);
            let text = |p: Option<&'static CStr>| p.unwrap();
            assert_eq!(text(desc.resources.strings), c"ship.androsynth.text");
            assert_eq!(text(desc.resources.icons), c"ship.androsynth.icons");
            assert_eq!(
                text(desc.resources.melee_icon),
                c"ship.androsynth.meleeicons"
            );
            assert_eq!(desc.fleet.strength, u16::MAX);
            assert_eq!(
                (desc.fleet.known_loc.x, desc.fleet.known_loc.y),
                (4999, 4999)
            );

            let c = desc.stats.characteristics;
            assert_eq!(
                (c.max_thrust, c.thrust_increment, c.energy_regeneration),
                (24, 3, 1)
            );
            assert_eq!(
                (c.weapon_energy_cost, c.special_energy_cost, c.energy_wait),
                (3, 2, 8)
            );
            assert_eq!((c.turn_wait, c.thrust_wait, c.weapon_wait), (4, 0, ""));
            assert_eq!((c.special_wait, c.ship_mass), (0, 6));

            let sizes = ["large", "medium", "small"];
            for (i, size) in sizes.iter().enumerate() {
                assert_eq!(
                    text(desc.resources.ship[i]).to_str().unwrap(),
                    format!("ship.androsynth.graphics.guardian.{size}")
                );
                assert_eq!(
                    text(desc.resources.weapon[i]).to_str().unwrap(),
                    format!("ship.androsynth.graphics.bubble.{size}")
                );
                assert_eq!(
                    text(desc.resources.special[i]).to_str().unwrap(),
                    format!("ship.androsynth.graphics.blazer.{size}")
                );
            }
            assert_eq!(
                text(desc.resources.captain),
                c"ship.androsynth.graphics.captain"
            );
            assert_eq!(text(desc.resources.victory), c"ship.androsynth.ditty");
            assert_eq!(text(desc.resources.sounds), c"ship.androsynth.sounds");

            // LONG_RANGE_WEAPON >> 2
            assert_eq!(desc.stats.intelligence.weapon_range, 1000);
            assert_eq!(desc.stats.intelligence.maneuverability, "");
            assert!(desc.callbacks()[4] != "");
            assert!(desc.callbacks()[0] != "");
            assert!(desc.callbacks()[1] != "");
            assert!(desc.callbacks()[2] != "");
            assert!(desc.callbacks()[3] != "");
        }
    })
}

#[test]
fn bubble_is_launched_with_the_c_missile_block() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            ship.ship_mut().state.facing = 4;
            ship.element_mut().state.next.location = Point { x: 1000, y: 2000 };
            let bubbles = ship.weapon(1);

            let bubble = bubbles[0].expect("allocated weapon");
            assert_eq!(battle::get(bubble).state.life, 200);
            assert_eq!(battle::get(bubble).state.hits, 3);
            assert_eq!(battle::get(bubble).state.mass, 2);
            assert_eq!(battle::get(bubble).state.turn, "");
            assert_eq!(battle::get(bubble).state.thrust, 3);
            assert_ne!(battle::get(bubble).state.flags & IGNORE_SIMILAR as u16, "");
            assert!(battle::get(bubble).state.pre.is_some());
            // DISPLAY_TO_WORLD (8) world units per tick along the ship facing.
            assert_eq!(
                velocity_fields(&battle::get(bubble).state.velocity),
                velocity_toward(32, 4)
            );
            battle_context::dispose(bubble);
        }
    })
}

#[test]
fn bubble_wait_nibbles_count_down_then_retarget_with_the_c_rng_order() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            let bubbles = ship.weapon(1);
            let bubble = bubbles[0].expect("allocated weapon");
            let preprocess = battle::get(bubble).state.pre.unwrap();

            // thrust wait in the high nibble, turn wait in the low nibble.
            let launch_velocity = velocity_fields(&battle::get(bubble).state.velocity);
            battle::get_mut(bubble).state.turn = 0x32;
            hooks::invoke_element(preprocess, bubble);
            assert_eq!(battle::get(bubble).state.turn, 0x21);
            hooks::invoke_element(preprocess, bubble);
            assert_eq!(battle::get(bubble).state.turn, 0x10);
            assert_eq!(battle::get(bubble).state.flags & CHANGING as u16, "");
            assert_eq!(
                velocity_fields(&battle::get(bubble).state.velocity),
                launch_velocity
            );

            // Thrust wait expires and the turn wait is zero: one draw for the new
            // thrust wait, then no target in the queue so one draw for the facing.
            battle::get_mut(bubble).state.turn = 0;
            seed_random(0x5eed);
            let thrust_draw = random();
            let facing_draw = random();
            seed_random(0x5eed);
            hooks::invoke_element(preprocess, bubble);
            let thrust_wait = (thrust_draw as u16 & 3) as u8;
            assert_eq!(battle::get(bubble).state.turn, make_byte(2, thrust_wait));
            assert_ne!(battle::get(bubble).state.flags & CHANGING as u16, "");
            assert_eq!(
                velocity_fields(&battle::get(bubble).state.velocity),
                velocity_toward(32, facing_draw as u16)
            );
            // Exactly two draws were consumed.
            let next_draw = random();
            seed_random(0x5eed);
            random();
            random();
            assert_eq!(next_draw, random());
            battle_context::dispose(bubble);
        }
    })
}

#[test]
fn bubble_steers_toward_the_nearest_enemy_with_a_random_wobble() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            let bubbles = ship.weapon(1);
            let bubble = bubbles[0].expect("allocated weapon");
            let preprocess = battle::get(bubble).state.pre.unwrap();
            battle::get_mut(bubble).state.current.location = Point { x: 0, y: 0 };
            battle::get_mut(bubble).state.next.location = Point { x: 0, y: 0 };

            // East of the bubble: a short turn (delta facing 4), then a positive
            // wobble. West of it: delta facing 12, then a negative wobble.
            for (location, turn_is_short) in [
                (Point { x: 300, y: 0 }, true),
                (Point { x: -300, y: 0 }, false),
            ] {
                let mut enemy_ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, 1);
                enemy_ship.descriptor_mut().stats.ship_info.crew_level = 5;
                enemy_ship.element_mut().state.set_life_span(1);
                enemy_ship.element_mut().state.current.location = location;
                enemy_ship.element_mut().state.next.location = location;
                battle::prim_mut(enemy_ship.id).kind = STAMP_PRIMITIVE;
                enemy_ship.queue();
                let enemy = enemy_ship.id;
                battle::get_mut(bubble).target = None;
                let mut tracked_facing: u16 = 0;
                let delta = crate::battle_context::with(|cx| {
                    let mut subject = cx.weapon_origin(bubbles[0].unwrap());
                    cx.track_subject(&mut subject, &mut tracked_facing)
                });
                assert_eq!((delta > 0 && delta < 8), turn_is_short, "delta {delta}");
                assert!(delta > 0 && delta != 8);

                battle::get_mut(bubble).state.turn = 0x30;
                seed_random(77);
                let wobble = random() as u16 & 7;
                seed_random(77);
                hooks::invoke_element(preprocess, bubble);
                let facing = if turn_is_short {
                    tracked_facing.wrapping_add(wobble)
                } else {
                    tracked_facing.wrapping_sub(wobble)
                };
                assert_eq!(battle::get(bubble).state.turn, make_byte(2, 2));
                assert_eq!(
                    velocity_fields(&battle::get(bubble).state.velocity),
                    velocity_toward(32, facing)
                );

                // Remove this enemy before trying the other side.
                let handle = battle::tail();
                assert_eq!(handle, Some(enemy));
                drop(enemy_ship);
            }
            battle_context::dispose(bubble);
        }
    })
}

/// Runs the Guardian to Blazer switch exactly as consecutive engine frames do:
/// preprocess picks the form, postprocess finishes the transformation.
fn enter_blazer(ship: &mut Ship) {
    ship.ship_mut().state.status = (SPECIAL | WEAPON) as u16;
    ship.preprocess();
    ship.postprocess();
}

#[test]
fn special_switches_to_blazer_and_saves_the_collision_function() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            ship.element_mut().state.collide = Some(uqm_engine::battle::CollisionHook::new(
                "test::original_collision",
                original_collision,
            ));
            ship.element_mut().state.mass = 6;
            ship.element_mut().state.turn = 3;
            ship.element_mut().state.thrust = 3;

            ship.ship_mut().state.status = (SPECIAL | WEAPON) as u16;
            ship.preprocess();
            let frames = ship.element_mut().state.next.image.frames.clone();
            assert_eq!(frames, ship.special_frames());
            // Weapon is suppressed on the switching frame; special is still held.
            assert_eq!(ship.ship_mut().state.status, SPECIAL as u16);
            assert_ne!(ship.element_mut().state.flags & CHANGING as u16, "");
            assert!(matches!(ship.descriptor_mut().stats.state, RaceState::None));

            ship.postprocess();
            let c = ship.descriptor_mut().stats.characteristics;
            assert_eq!(c.energy_regeneration, 0xff, "BLAZER_DEGENERATION as BYTE");
            assert_eq!(ship.ship_mut().state.energy_counter, 8);
            assert_eq!(ship.element_mut().state.turn, "");
            assert_eq!(ship.element_mut().state.thrust, "");
            assert_eq!(
                c.special_wait, 4,
                "special_wait keeps the Guardian turn_wait"
            );
            assert_eq!(c.turn_wait, 1);
            assert_eq!(ship.element_mut().state.mass, 1);

            // The engine copy owns a block that remembers the original handler.
            assert!(matches!(
                ship.descriptor_mut().stats.state,
                RaceState::Androsynth { .. }
            ));
            let saved = ship.saved_collision();
            assert_eq!(
                address(saved),
                address(Some(uqm_engine::battle::CollisionHook::new(
                    "test::original_collision",
                    original_collision
                )))
            );
            assert!(ship.element_mut().state.collide.is_some());
            assert_ne!(
                address(ship.element_mut().state.collide),
                address(Some(uqm_engine::battle::CollisionHook::new(
                    "test::original_collision",
                    original_collision
                )))
            );
            assert!(
                matches!(
                    battle::descriptor(SPECIES_ID_ANDROSYNTH_ID).stats.state,
                    RaceState::None
                ),
                "the template descriptor never owns collision data"
            );

            ship.uninit();
            assert!(matches!(ship.descriptor_mut().stats.state, RaceState::None));
            ship.uninit();
            assert!(matches!(ship.descriptor_mut().stats.state, RaceState::None));
        }
    })
}

#[test]
fn low_energy_special_flashes_text_without_switching() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            ship.descriptor_mut().stats.ship_info.energy_level = 1;
            ship.ship_mut().state.status = (SPECIAL | WEAPON) as u16;
            ship.preprocess();
            let frames = ship.element_mut().state.next.image.frames.clone();
            assert_eq!(frames, ship.ship_frames());
            assert_eq!(ship.element_mut().state.flags & CHANGING as u16, "");
            // The status word written back is the one read before DeltaEnergy.
            assert_eq!(ship.ship_mut().state.status, (SPECIAL | WEAPON) as u16);
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 1);
        }
    })
}

#[test]
fn blazer_thrusts_on_its_own_and_turns_one_facing_per_tick() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            enter_blazer(&mut ship);

            // Thrust wait ticks down before the blazer accelerates.
            ship.element_mut().state.thrust = 2;
            ship.ship_mut().state.status = (THRUST | WEAPON | SPECIAL | LEFT) as u16;
            ship.preprocess();
            assert_eq!(ship.element_mut().state.thrust, 1);
            assert_eq!(ship.ship_mut().state.status, LEFT as u16);
            assert_eq!(velocity_fields(&ship.element_mut().state.velocity), [0; 9]);

            ship.element_mut().state.thrust = 0;
            ship.ship_mut().state.facing = 5;
            ship.ship_mut().state.status = (THRUST | WEAPON | SPECIAL | LEFT) as u16;
            ship.preprocess();
            assert_eq!(
                ship.ship_mut().state.status,
                (LEFT | SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16
            );
            assert_eq!(
                velocity_fields(&ship.element_mut().state.velocity),
                velocity_toward(60, 4)
            );

            ship.ship_mut().state.facing = 15;
            ship.ship_mut().state.status = RIGHT as u16;
            ship.preprocess();
            // facing 16 wraps to 0
            assert_eq!(
                velocity_fields(&ship.element_mut().state.velocity),
                velocity_toward(60, "")
            );

            // A blocked turn keeps the facing.
            ship.element_mut().state.turn = 1;
            ship.ship_mut().state.facing = 15;
            ship.ship_mut().state.status = RIGHT as u16;
            ship.preprocess();
            assert_eq!(
                velocity_fields(&ship.element_mut().state.velocity),
                velocity_toward(60, 15)
            );
        }
    })
}

#[test]
fn blazer_clamps_turn_wait_against_vux_slowing() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            enter_blazer(&mut ship);
            ship.descriptor_mut().stats.characteristics.turn_wait = 5;
            ship.descriptor_mut().stats.characteristics.special_wait = 4;
            ship.element_mut().state.thrust = 1;
            ship.ship_mut().state.status = 0;
            ship.preprocess();
            assert_eq!(ship.descriptor_mut().stats.characteristics.turn_wait, 1);
            assert_eq!(ship.descriptor_mut().stats.characteristics.special_wait, 8);
        }
    })
}

#[test]
fn exhausted_blazer_reverts_and_restores_the_saved_collision_function() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            ship.element_mut().state.collide = Some(uqm_engine::battle::CollisionHook::new(
                "test::original_collision",
                original_collision,
            ));
            enter_blazer(&mut ship);
            let blazer_handler = address(ship.element_mut().state.collide);
            let blazer_farray = ship.special_frames();
            assert_eq!(ship.element_mut().state.next.image.frames, blazer_farray);

            // Moving, turning and out of energy.
            uqm_modes::battle::velocity::set_velocity_vector(
                &mut ship.element_mut().state.velocity,
                60,
                3,
            );
            ship.descriptor_mut().stats.ship_info.energy_level = 0;
            ship.ship_mut().state.status =
                (LEFT | RIGHT | THRUST | SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16;
            ship.element_mut().state.flags &= !(CHANGING as u16);
            ship.preprocess();

            let frames = ship.element_mut().state.next.image.frames.clone();
            assert_eq!(frames, ship.ship_frames());
            assert_ne!(ship.element_mut().state.flags & CHANGING as u16, "");
            assert_eq!(velocity_fields(&ship.element_mut().state.velocity), [0; 9]);
            assert_eq!(ship.ship_mut().state.status, "");
            assert_eq!(ship.descriptor_mut().stats.characteristics.turn_wait, 4);
            assert_eq!(
                ship.descriptor_mut()
                    .stats
                    .characteristics
                    .energy_regeneration,
                1
            );
            assert_eq!(ship.element_mut().state.mass, 6);
            assert_ne!(address(ship.element_mut().state.collide), blazer_handler);
            assert_eq!(
                address(ship.element_mut().state.collide),
                address(Some(uqm_engine::battle::CollisionHook::new(
                    "test::original_collision",
                    original_collision
                )))
            );

            // The block stays with the descriptor until uninit frees it once.
            assert!(matches!(
                ship.descriptor_mut().stats.state,
                RaceState::Androsynth { .. }
            ));
            ship.uninit();
            assert!(matches!(ship.descriptor_mut().stats.state, RaceState::None));
        }
    })
}

#[test]
fn transforming_again_replaces_the_saved_block_instead_of_leaking_it() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form();
            ship.element_mut().state.collide = Some(uqm_engine::battle::CollisionHook::new(
                "test::original_collision",
                original_collision,
            ));
            enter_blazer(&mut ship);
            let first_saved = ship.saved_collision();
            assert_eq!(address(first_saved), Some("test::original_collision"));

            // Revert, restore the original handler, then transform a second time.
            ship.descriptor_mut().stats.ship_info.energy_level = 0;
            ship.ship_mut().state.status = 0;
            ship.preprocess();
            ship.descriptor_mut().stats.ship_info.energy_level = 24;
            assert_eq!(
                address(ship.element_mut().state.collide),
                address(Some(uqm_engine::battle::CollisionHook::new(
                    "test::original_collision",
                    original_collision
                )))
            );
            enter_blazer(&mut ship);
            assert!(matches!(
                ship.descriptor_mut().stats.state,
                RaceState::Androsynth { .. }
            ));
            assert_eq!(
                address(ship.saved_collision()),
                address(Some(uqm_engine::battle::CollisionHook::new(
                    "test::original_collision",
                    original_collision
                )))
            );
            ship.uninit();
            assert!(matches!(ship.descriptor_mut().stats.state, RaceState::None));
        }
    })
}

fn intelligence(ship: &mut Ship, concerns: &mut [Concern; 4]) {
    // A zero concern count lets only the Androsynth decisions run; the shared
    // cyborg pass has nothing to evaluate.
    ship.think(ship.id, concerns, "");
}

fn concern_slot(index: u32) -> usize {
    index as usize
}

#[test]
fn blazer_ai_ignores_crew_and_avoids_only_finite_life_weapons() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_ANDROSYNTH_ID, "").blazer_form();
            let other = Object::new(&_battle);
            let weapon_slot = concern_slot(ENEMY_WEAPON_INDEX);

            for (flags, expect_avoid) in [
                (FINITE_LIFE as u16, true),
                ((FINITE_LIFE | CREW_OBJECT) as u16, false),
                (0, false),
            ] {
                let mut weapon = Object::new(&_battle);
                weapon.element_mut().state.flags = flags;
                let mut concerns: [Concern; 4] = [Concern::default(); 4];
                concerns[concern_slot(CREW_OBJECT_INDEX)].object = Some(other.id);
                concerns[weapon_slot].object = Some(weapon.id);
                concerns[weapon_slot].movement = MOVEMENT_STATE_ENTICE;
                intelligence(&mut ship, &mut concerns);
                assert!(concerns[concern_slot(CREW_OBJECT_INDEX)].object.is_none());
                if expect_avoid {
                    assert_eq!(concerns[weapon_slot].object, Some(weapon.id));
                    assert_eq!(concerns[weapon_slot].movement, MOVEMENT_STATE_AVOID);
                } else {
                    assert!(concerns[weapon_slot].object.is_none());
                }
            }

            // Weapons that are not luring keep their state.
            let mut weapon = Object::new(&_battle);
            weapon.element_mut().state.flags = 0;
            let mut concerns: [Concern; 4] = [Concern::default(); 4];
            concerns[weapon_slot].object = Some(weapon.id);
            concerns[weapon_slot].movement = MOVEMENT_STATE_PURSUE;
            intelligence(&mut ship, &mut concerns);
            assert_eq!(concerns[weapon_slot].object, Some(weapon.id));
            assert_eq!(concerns[weapon_slot].movement, MOVEMENT_STATE_PURSUE);
        }
    })
}

struct Opponent<'a> {
    ship: Ship<'a>,
}

impl<'a> Opponent<'a> {
    fn new(_battle: &'a Battle, weapon_range: u16, crew: u16, maneuverability: u16) -> Self {
        let mut ship = Ship::bare(_battle, SPECIES_ID_ANDROSYNTH_ID, 1);
        ship.descriptor_mut().stats.intelligence.weapon_range = weapon_range;
        ship.descriptor_mut().stats.intelligence.maneuverability = maneuverability;
        ship.element_mut().state.hits = crew;
        Self { ship }
    }
}

struct Duel<'a> {
    ship: Ship<'a>,
    enemy: Opponent<'a>,
    concerns: [Concern; 4],
}

impl<'a> Duel<'a> {
    fn new(_battle: &'a Battle, enemy: Opponent<'a>, which_turn: u16) -> Self {
        let mut duel = Self {
            ship: Ship::bare(_battle, SPECIES_ID_ANDROSYNTH_ID, "").guardian_form(),
            enemy,
            concerns: Default::default(),
        };
        let slot = &mut duel.concerns[concern_slot(ENEMY_SHIP_INDEX)];
        slot.object = Some(duel.enemy.ship.id);
        slot.which_turn = which_turn;
        duel
    }

    fn weapon_threat(mut self, threat: ElementId, which_turn: u16) -> Self {
        let slot = &mut self.concerns[concern_slot(ENEMY_WEAPON_INDEX)];
        slot.object = Some(threat);
        slot.which_turn = which_turn;
        self
    }

    fn run(&mut self) {
        intelligence(&mut self.ship, &mut self.concerns)
    }

    fn enemy_state(&self) -> u32 {
        self.concerns[concern_slot(ENEMY_SHIP_INDEX)].movement
    }

    fn input(&mut self) -> u8 {
        self.ship.ship_mut().state.input
    }
}

#[test]
fn guardian_ai_entices_only_under_the_c_conditions() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        let long = 1000;
        // (special counter, energy, enemy range, enemy crew, enemy maneuverability,
        //  which_turn, expected enticing)
        let cases: [(u8, u8, u16, u16, u16, u16, bool); 13] = [
            (0, 24, long, 5, 0, 10, false),
            (1, 24, long, 5, 0, 10, true),
            (1, 24, long, 5, 0, 17, false),
            (0, 7, long, 5, 0, 10, true),
            (0, 8, long, 5, 0, 10, false),
            (0, 24, 200, 4, 0, 10, true),
            (0, 24, 201, 4, 0, 10, false),
            (0, 24, 200, 3, 0, 10, false),
            (0, 24, long, 10, 26, 10, true),
            (0, 24, long, 9, 26, 10, false),
            (0, 24, long, 10, 25, 10, false),
            (0, 24, long, 10, 26, 16, true),
            (0, 24, long, 10, 26, 17, false),
        ];
        for (counter, energy, range, crew, maneuver, turn, enticing) in cases {
            let mut duel = Duel::new(
                &_battle,
                Opponent::new(&_battle, range, crew, maneuver),
                turn,
            );
            duel.ship.ship_mut().state.special_counter = counter;
            duel.ship.descriptor_mut().stats.ship_info.energy_level = energy;
            duel.run();
            let expected = if enticing {
                MOVEMENT_STATE_ENTICE
            } else {
                MOVEMENT_STATE_PURSUE
            };
            assert_eq!(
                duel.enemy_state(),
                expected,
                "counter {counter} energy {energy} range {range} crew {crew} \
             maneuver {maneuver} turn {turn}"
            );
        }
    })
}

#[test]
fn guardian_ai_morphs_when_threatened_or_when_outranging_is_possible() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            let missile = Object::new(&_battle);
            let run = |range, crew, maneuver, turn, energy, threat: Option<u16>, preset: bool| {
                let mut duel = Duel::new(
                    &_battle,
                    Opponent::new(&_battle, range, crew, maneuver),
                    turn,
                );
                duel.ship.descriptor_mut().stats.ship_info.energy_level = energy;
                if preset {
                    duel.ship.ship_mut().state.input = SPECIAL as u8;
                }
                if let Some(threat_turn) = threat {
                    duel = duel.weapon_threat(missile.id, threat_turn);
                }
                duel.run();
                duel.input() & SPECIAL as u8 != 0
            };

            // A close threat always opens the blazer.
            assert!(run(1000, 5, 0, 17, 24, Some(4), false));
            assert!(run(1000, 5, 0, 17, 7, Some(4), false));
            assert!(!run(1000, 5, 0, 17, 24, Some(5), false));
            // Enemy outranges twice our weapon range (2000).
            assert!(run(2000, 5, 0, 17, 24, None, false));
            assert!(!run(1999, 5, 0, 17, 24, None, false));
            // Without enough energy the lure is not attempted.
            assert!(!run(2000, 5, 0, 17, 7, None, false));
            // Nearby, fragile or short-ranged targets are lured below turn 16.
            assert!(run(1000, 5, 0, 15, 24, None, false));
            assert!(!run(1000, 5, 0, 16, 24, None, false));
            assert!(!run(200, 5, 0, 15, 24, None, false));
            assert!(run(200, 3, 0, 15, 24, None, false));
            assert!(!run(1000, 10, 26, 15, 24, None, false));
            assert!(run(1000, 10, 25, 15, 24, None, false));
            // A held special request is dropped when nothing justifies it.
            assert!(!run(1000, 5, 0, 17, 24, None, true));
            // And is kept while the special is cooling down.
            let mut duel = Duel::new(&_battle, Opponent::new(&_battle, 1000, 5, ""), 17);
            duel.ship.ship_mut().state.special_counter = 3;
            duel.ship.ship_mut().state.input = SPECIAL as u8;
            duel.run();
            assert_ne!(duel.input() & SPECIAL as u8, "");
        }
    })
}

#[test]
fn guardian_ai_fires_when_close_or_when_the_target_is_ahead_of_the_drift() {
    battle_context::run(|_| {
        let _battle = Battle::new(32);
        {
            // Keep the special in cooldown so only the weapon decision runs, and
            // let the enemy hold any state other than pursuit.
            let fire = |turn: u16, enemy_north: bool, weapon_counter: u8| {
                let mut duel = Duel::new(&_battle, Opponent::new(&_battle, 1000, 5, ""), turn);
                duel.ship.ship_mut().state.special_counter = 1;
                duel.ship.ship_mut().state.weapon_counter = weapon_counter;
                duel.ship.element_mut().state.next.location = Point { x: 5000, y: 5000 };
                let dy = if enemy_north { -400 } else { 400 };
                duel.enemy.ship.element_mut().state.next.location = Point {
                    x: 5000,
                    y: 5000 + dy,
                };
                uqm_modes::battle::velocity::set_velocity_vector(
                    &mut duel.ship.element_mut().state.velocity,
                    20,
                    0,
                );
                duel.run();
                assert_eq!(duel.enemy_state(), MOVEMENT_STATE_ENTICE);
                duel.input() & WEAPON as u8 != 0
            };

            assert_eq!(arctan(0, -400), "");
            assert_eq!(arctan(0, 400), HALF_CIRCLE);

            assert!(fire(4, false, ""), "point blank");
            assert!(fire(8, true, ""), "drifting toward the target");
            assert!(!fire(8, false, ""), "drifting away from the target");
            assert!(!fire(13, true, ""), "too far for the drift rule");
            assert!(!fire(4, true, 1), "weapon cooling down");

            // The blazer request suppresses firing.
            let mut duel = Duel::new(&_battle, Opponent::new(&_battle, 2000, 5, ""), 4);
            duel.run();
            assert_ne!(duel.input() & SPECIAL as u8, "");
            assert_eq!(duel.input() & WEAPON as u8, "");
        }
    })
}

#[path = "support/hooks.rs"]
mod hooks;

#[test]
fn guardian_preprocess_keeps_an_absent_optional_image_set() {
    battle_context::run(|_| {
        let pool = Battle::new(8);
        let mut ship = Ship::bare(&pool, SPECIES_ID_ANDROSYNTH_ID, "");
        {
            assert!(ship.element_mut().state.current.image.frames.is_absent());
            ship.preprocess();
            assert!(ship.element_mut().state.current.image.frames.is_absent());
            assert!(ship.element_mut().state.next.image.frames.is_absent());
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 24);
        }
    });
}
