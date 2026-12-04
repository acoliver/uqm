//! Exercise Orz's native callbacks with the linked engine queue and physics.
#![forbid(unsafe_code)]

use crate::battle_context::seed_random;
use uqm_content::ships::races::{intruder_preprocess, marine_collision};
use uqm_engine::battle::ai_constants::ENEMY_SHIP_INDEX;
use uqm_engine::battle::ai_constants::FIRES_FORE;
use uqm_engine::battle::ai_constants::IGNORE_SIMILAR;
use uqm_engine::battle::ai_constants::LEFT;
use uqm_engine::battle::ai_constants::MOVEMENT_STATE_ENTICE;
use uqm_engine::battle::ai_constants::POINT_DEFENSE;
use uqm_engine::battle::ai_constants::RIGHT;
use uqm_engine::battle::ai_constants::SEEKING_SPECIAL;
use uqm_engine::battle::ai_constants::SPECIAL;
use uqm_engine::battle::ai_constants::THRUST;
use uqm_engine::battle::ai_constants::WEAPON;
use uqm_engine::battle::ElementId;
#[path = "support/battle_context.rs"]
mod battle_context;

#[path = "support/battle.rs"]
mod battle;
use crate::battle_context::random;
use battle::{Battle, Ship};
use uqm_content::ships::native::{
    angle_to_facing, cosine, facing_to_angle, normalize_facing, sine,
};
use uqm_engine::battle::flags::{
    APPEARING, CHANGING, COLLISION, CREW_OBJECT, DISAPPEARING, FINITE_LIFE, NEUTRAL_PLAYER_NUM,
    NONSOLID, PLAYER_SHIP, POINT_PRIMITIVE, POST_PROCESS, PRE_PROCESS, SHIP_AT_MAX_SPEED,
    SHIP_BEYOND_MAX_SPEED, SHIP_IN_GRAVITY_WELL, STAMPFILL_PRIMITIVE,
};
use uqm_engine::battle::Concern;
use uqm_engine::battle::{CollisionFn, ElementFn};
use uqm_engine::battle::{EMPTY_PRIMITIVE, STAMP_PRIMITIVE};
use uqm_engine::graphics::geometry::Color;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::arctan;
use uqm_engine::math::velocity::{VelocityDesc, VELOCITY_SHIFT};
use uqm_engine::species::species_id::SPECIES_ID_ORZ_ID;

fn orz(battle: &Battle, player: i16) -> Ship<'_> {
    let mut ship = Ship::with_frames(battle, SPECIES_ID_ORZ_ID, player, [16, 16, 32], [4, 4]);
    ship.descriptor_mut().stats.ship_info.icons = ship.raw_frame(0, 0);
    ship
}

trait OrzFixture {
    fn at(&mut self, x: i16, y: i16);
    fn install_turret(&mut self) -> ElementId;
    fn tick_turret(&mut self) -> ElementId;
    fn launch(&mut self) -> ElementId;
    fn missile(&mut self) -> ElementId;
}
impl OrzFixture for Ship<'_> {
    fn at(&mut self, x: i16, y: i16) {
        battle::get_mut(self.id).state.current.location = Point { x, y };
        battle::get_mut(self.id).state.next.location = Point { x, y };
    }

    fn install_turret(&mut self) -> ElementId {
        battle::get_mut(self.id).state.flags |= APPEARING as u16;
        self.preprocess();
        battle::get_mut(self.id).state.flags &= !(APPEARING as u16);
        let turret = battle::succ(self.id).unwrap_or_else(|| panic!("queued turret"));
        assert_eq!(
            battle::get(turret).parent,
            uqm_engine::battle::Parent::Ship(self.ship_id)
        );
        turret
    }

    fn tick_turret(&mut self) -> ElementId {
        let old = battle::succ(self.id).unwrap_or_else(|| panic!("queued turret"));
        let e = old;
        battle::get_mut(e).state.life = 0;
        hooks::invoke_element(
            battle::get(e)
                .state
                .post
                .unwrap_or_else(|| panic!("turret has a postprocess hook")),
            e,
        );
        battle_context::unlink(old);
        battle_context::dispose(old);
        battle::succ(self.id).unwrap_or_else(|| panic!("queued turret"))
    }

    fn launch(&mut self) -> ElementId {
        self.ship_mut().state.status = (SPECIAL | WEAPON) as u16;
        self.ship_mut().state.special_counter = 0;
        let tail = battle::tail().unwrap_or_else(|| panic!("queued element"));
        // Earlier objects have completed their appearing frame before this shot.
        battle::get_mut(tail).state.flags &= !(APPEARING as u16);
        self.tick_turret();
        assert_ne!(battle::tail(), Some(tail));
        let marine = battle::tail().unwrap_or_else(|| panic!("queued marine"));
        assert_eq!(
            battle::get(marine)
                .state
                .collide
                .unwrap_or_else(|| panic!("marine has a collision hook"))
                .id,
            "ships::races::orz_native::marine_collision"
        );
        battle::get_mut(marine).state.next = battle::get(marine).state.current.clone();
        marine
    }

    fn missile(&mut self) -> ElementId {
        let out = self.weapon_handles(1)[0].unwrap_or_else(|| panic!("allocated missile"));
        let e = out;
        assert!(battle::get(e).parent == uqm_engine::battle::Parent::None);
        battle::get_mut(e).parent = uqm_engine::battle::Parent::Ship(self.ship_id);
        battle::get_mut(e).state.next = battle::get(e).state.current.clone();
        out
    }
}

fn queued() -> Vec<ElementId> {
    let mut result = Vec::new();
    let mut cursor = battle::head();
    let mut previous = None;
    while let Some(h) = cursor {
        assert_eq!(battle::pred(h), previous);
        result.push(h);
        assert!(result.len() <= 255, "display queue cycle");
        previous = Some(h);
        cursor = battle::succ(h);
    }
    assert_eq!(previous, { battle::tail() });
    result
}

fn with_rng<T>(seed: u32, draws: usize, run: impl FnOnce() -> T) -> T {
    seed_random(seed);
    for _ in 0..draws {
        random();
    }
    let expected = random();
    seed_random(seed);
    let result = run();
    assert_eq!(random(), expected, "RNG draws {draws}, seed {seed}");
    result
}

fn seed_for_byte(byte: u8) -> u32 {
    (1..100_000)
        .find(|&seed| {
            seed_random(seed);
            random() as u8 == byte
        })
        .unwrap_or_else(|| panic!("seed for each intruder outcome boundary"))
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
    let mut v = VelocityDesc::new();
    uqm_modes::battle::velocity::set_velocity_vector(&mut v, speed, facing);
    velocity_fields(&v)
}

fn collide(marine: ElementId, target: ElementId) {
    crate::battle_context::with(|cx| {
        let a = marine;
        let b = target;
        marine_collision(
            cx,
            a,
            &mut Point { x: 0, y: 0 },
            b,
            &mut Point { x: 0, y: 0 },
        );
    });
}

fn intruder(e: ElementId) {
    crate::battle_context::with(|cx| {
        let id = e;
        intruder_preprocess(cx, id);
    });
}

fn intelligence(ship: &mut Ship<'_>, concerns: &mut [Concern; 4]) {
    // Isolate Orz's decisions after the real shared pass, with no movement concerns.
    ship.think(ship.id, concerns, 0);
}

#[test]
fn descriptor_preserves_c_resources_characteristics_and_callback_abi() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let d = battle::descriptor(SPECIES_ID_ORZ_ID);
            let race = d.race.unwrap();
            assert_eq!(
                d.stats.ship_info.ship_flags,
                (FIRES_FORE | SEEKING_SPECIAL) as u16
            );
            assert_eq!(d.stats.ship_info.ship_cost, 23);
            assert_eq!(
                (d.stats.ship_info.crew_level, d.stats.ship_info.max_crew),
                (16, 16)
            );
            assert_eq!(
                (d.stats.ship_info.energy_level, d.stats.ship_info.max_energy),
                (20, 20)
            );
            assert_eq!(d.resources.strings.unwrap(), c"ship.orz.text");
            assert_eq!(d.resources.icons.unwrap(), c"ship.orz.icons");
            assert_eq!(d.resources.melee_icon.unwrap(), c"ship.orz.meleeicons");
            assert!(d.stats.ship_info.race_strings.is_none());
            assert!(d.stats.ship_info.icons.is_null());
            assert!(d.stats.ship_info.melee_icon.is_null());
            assert_eq!(d.fleet.strength, 60);
            assert_eq!((d.fleet.known_loc.x, d.fleet.known_loc.y), (3608, 2637));
            let c = d.stats.characteristics;
            assert_eq!(
                (c.max_thrust, c.thrust_increment, c.energy_regeneration),
                (35, 5, 1)
            );
            assert_eq!(
                (c.weapon_energy_cost, c.special_energy_cost, c.energy_wait),
                (6, 0, 6)
            );
            assert_eq!(
                (
                    c.turn_wait,
                    c.thrust_wait,
                    c.weapon_wait,
                    c.special_wait,
                    c.ship_mass
                ),
                (1, 0, 4, 12, 4)
            );
            for (i, size) in ["large", "medium", "small"].iter().enumerate() {
                assert_eq!(
                    d.resources.ship[i].unwrap().to_str().unwrap(),
                    format!("ship.orz.graphics.nemesis.{size}")
                );
                assert_eq!(
                    d.resources.weapon[i].unwrap().to_str().unwrap(),
                    format!("ship.orz.graphics.howitzer.{size}")
                );
                assert_eq!(
                    d.resources.special[i].unwrap().to_str().unwrap(),
                    format!("ship.orz.graphics.turret.{size}")
                );
                assert!(d.ship_data.ship.view(i).is_absent());
                assert!(d.ship_data.weapon.view(i).is_absent());
                assert!(d.ship_data.special.view(i).is_absent());
            }
            assert_eq!(d.resources.captain.unwrap(), c"ship.orz.graphics.captain");
            assert_eq!(d.resources.victory.unwrap(), c"ship.orz.ditty");
            assert_eq!(d.resources.sounds.unwrap(), c"ship.orz.sounds");
            assert_eq!(d.stats.intelligence.weapon_range, 1440);
            assert_eq!(d.stats.intelligence.maneuverability, 0);
            assert!(race.preprocess.is_some());
            assert!(race.init_weapon.is_some());
            assert!(race.intelligence.is_some());
            assert!(race.postprocess.is_none());
            assert!(race.uninit.is_none());
            let _: ElementFn = intruder_preprocess;
            let _: CollisionFn = marine_collision;
            let mut changed = battle::descriptor(SPECIES_ID_ORZ_ID);
            changed.stats.characteristics.turn_wait = 99;
            changed.stats.ship_info.crew_level = 0;
            assert_eq!(changed.stats.characteristics.turn_wait, 99);
            assert_eq!(changed.stats.ship_info.crew_level, 0);
            let again = battle::descriptor(SPECIES_ID_ORZ_ID);
            assert_eq!(again.stats.characteristics.turn_wait, 1);
            assert_eq!(again.stats.ship_info.crew_level, 16);
            assert_eq!(again.callbacks(), d.callbacks());
        }
    })
}

#[test]
fn appearing_turret_is_inserted_immediately_after_ship_and_inputs_suppress_hull_and_gun() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            let enemy = orz(&_battle, 1);
            ship.ship_mut().state.facing = 7;
            let turret = with_rng(2, 0, || ship.install_turret());
            assert_eq!(queued(), vec![ship.id, turret, enemy.id]);
            assert_eq!(
                battle::get(turret).state.flags,
                (FINITE_LIFE | NONSOLID | IGNORE_SIMILAR) as u16
            );
            assert_eq!(battle::get(turret).state.life, 1);
            assert_eq!(
                battle::get(turret).state.current.image.frame.raw(),
                ship.raw_frame(2, 7)
            );
            assert_eq!(
                battle::get(turret).state.current.image.frames,
                ship.frame_set(2)
            );
            assert!(battle::get(turret).state.post.is_some());
            assert!(battle::get(turret).state.pre.is_none());
            assert!(battle::get(turret).state.collide.is_none());
            for (current, old, turn, weapon, expected_turn, expected_weapon) in [
                (SPECIAL | RIGHT | WEAPON, 0, 0, 0, 1, 1),
                (LEFT, SPECIAL, 0, 0, 1, 0),
                (SPECIAL | LEFT | WEAPON, 0, 2, 9, 2, 9),
                (SPECIAL | WEAPON, 0, 0, 0, 0, 1),
                (RIGHT | WEAPON, 0, 0, 0, 0, 0),
            ] {
                ship.ship_mut().state.status = current as u16;
                ship.ship_mut().state.old_status = old as u16;
                ship.ship_mut().state.weapon_counter = weapon;
                battle::get_mut(ship.id).state.turn = turn;
                with_rng(2, 0, || ship.preprocess());
                assert_eq!(battle::get(ship.id).state.turn, expected_turn);
                assert_eq!(ship.ship_mut().state.weapon_counter, expected_weapon);
            }
        }
    })
}

#[test]
fn howitzer_rotates_before_firing_with_byte_wrap_and_exact_missile_fields() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 1);
            let turret = ship.install_turret();
            ship.at(i16::MAX - 10, i16::MIN + 10);
            battle::get_mut(ship.id).state.next.location = Point { x: -1234, y: 2345 };
            for (status, offset, wait, expected_offset, expected_wait) in [
                (SPECIAL | RIGHT, 255, 0, 0, 4),
                (SPECIAL | LEFT, 0, 0, 255, 4),
                (SPECIAL | LEFT | RIGHT, 3, 0, 4, 4),
                (SPECIAL | RIGHT, 9, 1, 9, 1),
                (RIGHT, 9, 0, 9, 0),
            ] {
                ship.ship_mut().state.facing = 15;
                ship.ship_mut().state.status = status as u16;
                battle::get_mut(turret).state.turn = wait;
                battle::get_mut(turret).state.thrust = offset;
                let h = with_rng(11, 0, || ship.missile());
                let missile = h;
                let face = normalize_facing(15 + i32::from(expected_offset));
                assert_eq!(battle::get(turret).state.turn, expected_wait);
                assert_eq!(battle::get(turret).state.thrust, expected_offset);
                assert_eq!(battle::get(missile).state.life, 12);
                assert_eq!(battle::get(missile).state.hits, 2);
                assert_eq!(battle::get(missile).state.mass, 3);
                assert_eq!(battle::get(missile).state.thrust, 1);
                assert_eq!(battle::get(missile).state.player, 1);
                assert_eq!(
                    battle::get(missile).state.flags,
                    (APPEARING | FINITE_LIFE | IGNORE_SIMILAR) as u16
                );
                assert_eq!(
                    battle::get(missile).state.current.image.frame.raw(),
                    ship.raw_frame(1, face as usize)
                );
                assert_eq!(
                    battle::get(missile).state.current.image.frames,
                    ship.frame_set(1)
                );
                assert_eq!(
                    velocity_fields(&battle::get(missile).state.velocity),
                    velocity_toward(120, face)
                );
                let a = facing_to_angle(i32::from(face));
                let dx = i32::from(cosine(a, 120 << VELOCITY_SHIFT)) >> VELOCITY_SHIFT;
                let dy = i32::from(sine(a, 120 << VELOCITY_SHIFT)) >> VELOCITY_SHIFT;
                assert_eq!(
                    battle::get(missile).state.current.location.x,
                    (-1234 + i32::from(cosine(a, 56)) - dx) as i16
                );
                assert_eq!(
                    battle::get(missile).state.current.location.y,
                    (2345 + i32::from(sine(a, 56)) - dy) as i16
                );
                assert!(battle::get(missile).state.pre.is_none());
                assert!(battle::get(missile).state.post.is_none());
                battle_context::dispose(h);
            }
        }
    })
}

#[test]
fn howitzer_ignores_friendlies_but_damages_enemies_through_engine_collision() {
    battle_context::run(|_| {
        let _battle = Battle::new(4);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            let h = ship.missile();
            let missile = h;
            let collision = battle::get(missile).state.collide.unwrap();
            let mut point = Point { x: 10, y: 20 };
            with_rng(17, 0, || {
                hooks::invoke_collision(
                    collision,
                    missile,
                    &mut point,
                    ship.id,
                    &mut Point { x: 0, y: 0 },
                )
            });
            assert_eq!(battle::get(ship.id).state.hits, 16);
            assert_eq!(battle::get(missile).state.life, 12);
            with_rng(17, 0, || {
                hooks::invoke_collision(
                    collision,
                    missile,
                    &mut point,
                    enemy.id,
                    &mut Point { x: 0, y: 0 },
                )
            });
            assert_eq!(battle::get(enemy.id).state.hits, 13);
            assert_eq!(enemy.descriptor_mut().stats.ship_info.crew_level, 13);
            assert_eq!(battle::get(missile).state.life, 0);
            assert_eq!(battle::get(missile).state.hits, 0);
            assert_ne!(
                battle::get(missile).state.flags & (COLLISION | NONSOLID | DISAPPEARING) as u16,
                0
            );
            battle_context::dispose(h);
        }
    })
}

#[test]
fn turret_replacement_decrements_wait_once_rotates_and_updates_firing_quadrant() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            ship.ship_mut().state.facing = 15;
            ship.ship_mut().state.status = (SPECIAL | RIGHT) as u16;
            let tint = Color {
                r: 3,
                g: 7,
                b: 11,
                a: 99,
            };
            battle::prim_mut(ship.id).kind = STAMPFILL_PRIMITIVE;
            battle::prim_mut(ship.id).color = tint;
            battle::get_mut(ship.id).state.next.location = Point { x: 123, y: -456 };
            for (expected_offset, expected_wait) in [(1, 3), (1, 2), (1, 1), (1, 0), (2, 3)] {
                let turret = with_rng(5, 0, || ship.tick_turret());
                assert_eq!(battle::get(turret).state.thrust, expected_offset);
                assert_eq!(battle::get(turret).state.turn, expected_wait);
                assert_eq!(battle::get(turret).state.life, 1);
                assert_eq!(
                    battle::get(turret).state.flags,
                    (FINITE_LIFE
                        | NONSOLID
                        | IGNORE_SIMILAR
                        | CHANGING
                        | PRE_PROCESS
                        | POST_PROCESS) as u16
                );
                assert_eq!(
                    (
                        battle::get(turret).state.current.location.x,
                        battle::get(turret).state.current.location.y
                    ),
                    (123, -456)
                );
                assert_eq!(
                    battle::get(turret).state.next.image.frame.raw(),
                    battle::get(turret).state.current.image.frame.raw()
                );
                assert_eq!(
                    (battle::get(turret).state.current.image.frame.raw()).index(),
                    normalize_facing(15 + i32::from(expected_offset))
                );
                assert_eq!(battle::prim(turret).kind, STAMPFILL_PRIMITIVE);
                assert_eq!(
                    (
                        battle::prim(turret).color.r,
                        battle::prim(turret).color.g,
                        battle::prim(turret).color.b,
                        battle::prim(turret).color.a
                    ),
                    (3, 7, 11, 99)
                );
            }
            ship.ship_mut().state.status = 0;
            for face in 0..16 {
                ship.ship_mut().state.facing = face;
                let old = battle::succ(ship.id).unwrap();
                battle::get_mut(old).state.thrust = 0;
                ship.tick_turret();
                let expected = (FIRES_FORE << (normalize_facing(i32::from(face) + 2) / 4)) as u16;
                assert_eq!(
                    ship.descriptor_mut().stats.ship_info.ship_flags,
                    SEEKING_SPECIAL as u16 | expected
                );
            }
        }
    })
}

#[test]
fn muzzle_flash_requires_an_appearing_friendly_stamp_and_animates_from_current() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            ship.ship_mut().state.facing = 4;
            ship.ship_mut().state.status = WEAPON as u16;
            let h = ship.missile();
            battle::put(h);
            let turret = with_rng(20, 0, || ship.tick_turret());
            let flash = battle::tail().unwrap();
            assert_ne!(flash, h);
            assert_eq!(battle::get(flash).state.life, 4);
            assert_eq!(
                battle::get(flash).state.current.image.frame.raw(),
                ship.raw_frame(2, 16)
            );
            assert_eq!(
                battle::get(flash).state.flags,
                (FINITE_LIFE | NONSOLID | IGNORE_SIMILAR | APPEARING) as u16
            );
            assert_eq!(
                battle::get(flash).parent,
                uqm_engine::battle::Parent::Ship(ship.ship_id)
            );
            let a = facing_to_angle(4);
            assert_eq!(
                battle::get(turret).state.current.location.x,
                (4000 - i32::from(cosine(a, 8))) as i16
            );
            assert_eq!(
                battle::get(turret).state.current.location.y,
                (4000 - i32::from(sine(a, 8))) as i16
            );
            assert_eq!(
                battle::get(flash).state.current.location.x,
                (i32::from(battle::get(turret).state.current.location.x) + i32::from(cosine(a, 56)))
                    as i16
            );
            assert_eq!(
                battle::get(flash).state.current.location.y,
                (i32::from(battle::get(turret).state.current.location.y) + i32::from(sine(a, 56)))
                    as i16
            );
            let animate = battle::get(flash).state.pre.unwrap();
            battle::get_mut(flash).state.next.image.frame = ship.frame(2, 25);
            battle::get_mut(flash).state.thrust = 2;
            with_rng(20, 0, || hooks::invoke_element(animate, flash));
            assert_eq!(
                battle::get(flash).state.next.image.frame.raw(),
                ship.raw_frame(2, 17)
            );
            assert_eq!(battle::get(flash).state.turn, 2);
            hooks::invoke_element(animate, flash);
            assert_eq!(battle::get(flash).state.turn, 1);
            assert_eq!(
                battle::get(flash).state.next.image.frame.raw(),
                ship.raw_frame(2, 17)
            );
            battle::get_mut(flash).state.flags &= !(APPEARING as u16);
            let before = queued().len();
            ship.tick_turret();
            assert_eq!(queued().len(), before);
        }
    })
}

#[test]
fn marines_launch_at_rear_with_exact_state_and_cost_only_after_allocation() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            for facing in [0, 4, 7, 15] {
                ship.ship_mut().state.facing = facing;
                ship.at(i16::MAX - 10, i16::MIN + 10);
                let old_crew = ship.descriptor_mut().stats.ship_info.crew_level;
                let marine = with_rng(50, 0, || ship.launch());
                assert_eq!(
                    battle::get(marine).state.flags,
                    (IGNORE_SIMILAR | APPEARING | CREW_OBJECT) as u16
                );
                assert_eq!(battle::get(marine).state.life, 1);
                assert_eq!(battle::get(marine).state.hits, 3);
                assert_eq!(battle::get(marine).state.mass, 1);
                assert_eq!(battle::get(marine).state.thrust, 0);
                assert_eq!(
                    battle::get(marine).state.turn,
                    (normalize_facing(i32::from(facing) + 8) << 4) as u8
                );
                assert_eq!(
                    battle::get(marine).state.current.image.frame.raw(),
                    ship.raw_frame(2, 20)
                );
                assert_eq!(
                    battle::get(marine).state.current.image.frames,
                    ship.frame_set(2)
                );
                assert_eq!(
                    battle::get(marine).parent,
                    uqm_engine::battle::Parent::Ship(ship.ship_id)
                );
                assert_eq!(battle::prim(marine).kind, STAMP_PRIMITIVE);
                assert_eq!(velocity_fields(&battle::get(marine).state.velocity), [0; 9]);
                assert!(battle::get(marine).state.pre.is_some());
                assert!(battle::get(marine).state.post.is_none());
                assert!(battle::get(marine).state.death.is_none());
                let a = facing_to_angle(i32::from(facing));
                assert_eq!(
                    battle::get(marine).state.current.location.x,
                    (i32::from(i16::MAX) - 10 - i32::from(cosine(a, 56))) as i16
                );
                assert_eq!(
                    battle::get(marine).state.current.location.y,
                    (i32::from(i16::MIN) + 10 - i32::from(sine(a, 56))) as i16
                );
                assert_eq!(
                    ship.descriptor_mut().stats.ship_info.crew_level,
                    old_crew - 1
                );
                assert_eq!(battle::get(ship.id).state.hits, old_crew - 1);
                assert_eq!(ship.ship_mut().state.special_counter, 12);
                assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 20);
                // Retain an aligned cached target so launch eligibility never ties.
                battle::get_mut(ship.id).target = Some(enemy.id);
            }
        }
    })
}

#[test]
fn marine_limit_counts_only_live_matching_nonfinite_nondisappearing_elements() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let mut marines = Vec::new();
            for _ in 0..8 {
                marines.push(ship.launch());
            }
            assert_eq!(ship.descriptor_mut().stats.ship_info.crew_level, 8);
            ship.ship_mut().state.special_counter = 0;
            battle::get_mut(battle::tail().unwrap()).state.flags &= !(APPEARING as u16);
            let before = queued().len();
            with_rng(5, 0, || ship.tick_turret());
            assert_eq!(queued().len(), before);
            assert_eq!(ship.ship_mut().state.special_counter, 0);
            for (i, flags) in [(0, FINITE_LIFE), (1, DISAPPEARING)] {
                battle::get_mut(marines[i]).state.flags |= flags as u16;
                ship.launch();
            }
            battle::get_mut(marines[2]).state.life = 0;
            ship.launch();
            battle::get_mut(marines[3]).state.current.image.frames = enemy.frame_set(2);
            ship.launch();
            assert_eq!(ship.descriptor_mut().stats.ship_info.crew_level, 4);
        }
    })
}

#[test]
fn launch_gates_require_both_keys_counter_zero_crew_and_a_trackable_enemy() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let enemy = orz(&_battle, 1);
            for (status, counter, crew, cloaked) in [
                (SPECIAL, 0, 16, false),
                (WEAPON, 0, 16, false),
                (SPECIAL | WEAPON, 1, 16, false),
                (SPECIAL | WEAPON, 0, 1, false),
                (SPECIAL | WEAPON, 0, 16, true),
            ] {
                ship.ship_mut().state.status = status as u16;
                ship.ship_mut().state.special_counter = counter;
                ship.descriptor_mut().stats.ship_info.crew_level = crew;
                battle::get_mut(ship.id).state.hits = crew;
                battle::get_mut(ship.id).target = None;
                battle::prim_mut(enemy.id).kind = if cloaked {
                    EMPTY_PRIMITIVE
                } else {
                    STAMP_PRIMITIVE
                };
                let before = queued().len();
                // No appearing tail stamp, so this cannot create a muzzle flash.
                battle::get_mut(enemy.id).state.flags &= !(APPEARING as u16);
                with_rng(3, 0, || ship.tick_turret());
                assert_eq!(queued().len(), before);
                assert_eq!(ship.descriptor_mut().stats.ship_info.crew_level, crew);
                assert_eq!(ship.ship_mut().state.special_counter, counter);
            }
        }
    })
}

#[test]
fn boarding_claims_first_unused_slot_and_immediately_kills_one_enemy_crew_without_rng() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let mut marines = Vec::new();
            for slot in 0..3 {
                let marine = ship.launch();
                battle::get_mut(enemy.id).state.flags |= COLLISION as u16;
                with_rng(10, 0, || collide(marine, enemy.id));
                assert_eq!(battle::get(marine).state.turn, slot);
                assert_eq!(battle::get(marine).state.thrust, 12);
                assert_eq!(
                    battle::get(marine).state.next.image.frame.raw(),
                    ship.raw_frame(2, 22 + slot as usize)
                );
                assert_eq!(
                    battle::get(marine).state.pre.unwrap().id,
                    "ships::races::orz_native::intruder_preprocess"
                );
                assert_eq!(
                    battle::get(marine).state.flags & (NONSOLID | CREW_OBJECT | COLLISION) as u16,
                    NONSOLID as u16
                );
                assert_eq!(battle::prim(marine).kind, EMPTY_PRIMITIVE);
                assert_eq!(battle::get(enemy.id).state.flags & COLLISION as u16, 0);
                marines.push(marine);
            }
            assert_eq!(enemy.descriptor_mut().stats.ship_info.crew_level, 13);
            battle::get_mut(marines[1]).state.life = 0;
            battle::get_mut(marines[1]).state.flags |= DISAPPEARING as u16;
            let marine = ship.launch();
            collide(marine, enemy.id);
            assert_eq!(battle::get(marine).state.turn, 1);
            assert_eq!(
                battle::get(marine).state.next.image.frame.raw(),
                ship.raw_frame(2, 23)
            );
            let crew = enemy.descriptor_mut().stats.ship_info.crew_level;
            collide(marine, enemy.id);
            assert_eq!(
                enemy.descriptor_mut().stats.ship_info.crew_level,
                crew,
                "nonsolid intruder cannot board twice"
            );
        }
    })
}

#[test]
fn marine_collision_handles_return_planets_nonships_and_last_enemy_crew() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            with_rng(8, 0, || collide(marine, ship.id));
            assert_eq!(ship.descriptor_mut().stats.ship_info.crew_level, 16);
            assert_eq!(battle::get(marine).state.life, 0);
            assert_eq!(battle::get(marine).state.hits, 0);
            assert_ne!(
                battle::get(marine).state.flags & (DISAPPEARING | NONSOLID | FINITE_LIFE) as u16,
                0
            );
            let marine = ship.launch();
            let object = battle::PoolElement::new();
            battle::get_mut(object.id).state.player = 1;
            battle::get_mut(object.id).state.mass = 100;
            battle::get_mut(marine).state.turn = 0xa0;
            battle::get_mut(marine).state.thrust = 7;
            collide(marine, object.id);
            assert_eq!(battle::get(marine).state.turn, 0xa5);
            assert_eq!(battle::get(marine).state.thrust, 4);
            assert_ne!(battle::get(marine).state.flags & COLLISION as u16, 0);
            assert_eq!(battle::get(marine).state.life, 1);
            battle::get_mut(marine).state.flags &= !(COLLISION as u16);
            battle::get_mut(object.id).state.mass = 101;
            collide(marine, object.id);
            assert_eq!(battle::get(marine).state.life, 0);
            assert_eq!(battle::get(marine).state.hits, 0);
            assert_eq!(
                battle::get(marine).state.flags & (NONSOLID | FINITE_LIFE) as u16,
                (NONSOLID | FINITE_LIFE) as u16
            );
            let marine = ship.launch();
            enemy.descriptor_mut().stats.ship_info.crew_level = 1;
            battle::get_mut(enemy.id).state.hits = 1;
            with_rng(8, 0, || collide(marine, enemy.id));
            assert_eq!(battle::get(enemy.id).state.hits, 0);
            assert_eq!(battle::get(enemy.id).state.life, 0);
            assert_eq!(battle::get(marine).state.flags & NONSOLID as u16, 0);
            assert_ne!(
                battle::get(marine).state.pre.unwrap().id,
                "ships::races::orz_native::intruder_preprocess"
            );
            assert_eq!(battle::get(marine).state.turn & 15, 5);
        }
    })
}

#[test]
fn marine_collision_ignores_finite_targets_dead_marines_and_in_progress_collisions() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            for (life, marine_flags, target_flags) in [
                (0, IGNORE_SIMILAR | CREW_OBJECT, PLAYER_SHIP),
                (1, IGNORE_SIMILAR | CREW_OBJECT | NONSOLID, PLAYER_SHIP),
                (1, IGNORE_SIMILAR | CREW_OBJECT | COLLISION, PLAYER_SHIP),
                (1, IGNORE_SIMILAR | CREW_OBJECT, PLAYER_SHIP | FINITE_LIFE),
            ] {
                battle::get_mut(marine).state.life = life;
                battle::get_mut(marine).state.flags = marine_flags as u16;
                battle::get_mut(marine).state.turn = 0x90;
                battle::get_mut(enemy.id).state.flags = target_flags as u16;
                with_rng(5, 0, || collide(marine, enemy.id));
                assert_eq!(enemy.descriptor_mut().stats.ship_info.crew_level, 16);
                assert_eq!(battle::get(marine).state.flags, marine_flags as u16);
                assert_eq!(battle::get(marine).state.turn, 0x90);
            }
        }
    })
}

#[test]
fn intruder_rng_byte_boundaries_distinguish_death_damage_and_no_action() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            collide(marine, enemy.id);
            let intruder_frame = battle::get(marine).state.next.image.frame.raw();
            for byte in [0, 15, 16, 143, 144, 255] {
                battle::get_mut(marine).state.life = 1;
                battle::get_mut(marine).state.flags = (IGNORE_SIMILAR | NONSOLID) as u16;
                battle::get_mut(marine).state.thrust = 1;
                enemy.descriptor_mut().stats.ship_info.crew_level = 10;
                battle::get_mut(enemy.id).state.hits = 10;
                battle::get_mut(enemy.id).state.next.location = Point { x: -123, y: 456 };
                let seed = seed_for_byte(byte);
                with_rng(seed, 1, || intruder(marine));
                assert_eq!(battle::get(marine).state.life, u16::from(byte >= 16));
                assert_eq!(
                    battle::get(marine).state.flags & DISAPPEARING as u16 != 0,
                    byte < 16
                );
                let damaged = (16..144).contains(&byte);
                assert_eq!(
                    enemy.descriptor_mut().stats.ship_info.crew_level,
                    if damaged { 9 } else { 10 }
                );
                assert_eq!(
                    battle::get(marine).state.thrust,
                    if damaged { 13 } else { 12 }
                );
                assert_eq!(
                    battle::get(marine).state.next.image.frame.raw(),
                    intruder_frame,
                    "silhouette changes do not replace marine identity frame"
                );
                assert_eq!(
                    (
                        battle::get(marine).state.next.location.x,
                        battle::get(marine).state.next.location.y
                    ),
                    (-123, 456)
                );
                assert_eq!(
                    battle::get(marine).state.pre.unwrap().id,
                    "ships::races::orz_native::intruder_preprocess"
                );
            }
        }
    })
}

#[test]
fn intruder_wait_resets_attack_silhouette_without_rng_then_counts_down() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            collide(marine, enemy.id);
            battle::get_mut(marine).state.thrust = 13;
            with_rng(8, 0, || intruder(marine));
            assert_eq!(battle::get(marine).state.thrust, 11);
            assert_eq!(enemy.descriptor_mut().stats.ship_info.crew_level, 15);
            for expected in (1..=10).rev() {
                with_rng(8, 0, || intruder(marine));
                assert_eq!(battle::get(marine).state.thrust, expected);
            }
            let seed = seed_for_byte(16);
            enemy.descriptor_mut().stats.ship_info.crew_level = 1;
            battle::get_mut(enemy.id).state.hits = 1;
            with_rng(seed, 1, || intruder(marine));
            assert_eq!(battle::get(enemy.id).state.life, 0);
            assert_eq!(
                battle::get(marine).state.life,
                1,
                "return begins on the next preprocess"
            );
            with_rng(seed, 1, || intruder(marine));
            assert_eq!(
                battle::get(marine).state.next.image.frame.raw(),
                ship.raw_frame(2, 21)
            );
            assert_eq!(battle::get(marine).state.flags & NONSOLID as u16, 0);
        }
    })
}

#[test]
fn intruder_returns_when_enemy_is_dead_or_absent_and_randomizes_facing_once() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            collide(marine, enemy.id);
            for absent in [false, true] {
                battle::get_mut(enemy.id).state.hits = 0;
                if absent {
                    battle_context::unlink(enemy.id);
                }
                for seed in 1..17 {
                    battle::get_mut(marine).state.flags = (IGNORE_SIMILAR | NONSOLID) as u16;
                    battle::get_mut(marine).state.thrust = 0;
                    battle::get_mut(marine).state.pre = Some(uqm_engine::battle::ElementHook::new(
                        "ships::races::orz_native::intruder_preprocess",
                        intruder_preprocess,
                    ));
                    battle::prim_mut(marine).kind = EMPTY_PRIMITIVE;
                    seed_random(seed);
                    let facing = normalize_facing(i32::from(random() as u8));
                    with_rng(seed, 1, || intruder(marine));
                    assert_eq!(battle::get(marine).state.turn, (facing << 4) as u8);
                    assert_eq!(battle::get(marine).state.thrust, 0);
                    assert_eq!(
                        battle::get(marine).state.flags,
                        (IGNORE_SIMILAR | CHANGING | CREW_OBJECT) as u16
                    );
                    assert_eq!(battle::prim(marine).kind, STAMP_PRIMITIVE);
                    assert_eq!(
                        battle::get(marine).state.current.image.frame.raw(),
                        ship.raw_frame(2, 21)
                    );
                    assert_eq!(
                        battle::get(marine).state.next.image.frame.raw(),
                        ship.raw_frame(2, 21)
                    );
                    assert_ne!(
                        battle::get(marine).state.pre.unwrap().id,
                        "ships::races::orz_native::intruder_preprocess"
                    );
                }
                if absent {
                    battle::put(enemy.id);
                }
            }
        }
    })
}

#[test]
fn returning_marine_tracks_owner_cannot_board_again_and_replenishes_crew() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            collide(marine, enemy.id);
            battle::get_mut(enemy.id).state.hits = 0;
            intruder(marine);
            battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4500 };
            battle::get_mut(marine).state.turn = 0;
            with_rng(10, 0, || {
                hooks::invoke_element(battle::get(marine).state.pre.unwrap(), marine)
            });
            assert_eq!(battle::get(marine).state.flags & IGNORE_SIMILAR as u16, 0);
            assert_eq!(
                battle::get(marine).state.next.image.frame.raw(),
                ship.raw_frame(2, 21)
            );
            battle::get_mut(enemy.id).state.hits = 15;
            collide(marine, enemy.id);
            assert_eq!(enemy.descriptor_mut().stats.ship_info.crew_level, 15);
            assert_eq!(battle::get(marine).state.flags & NONSOLID as u16, 0);
            with_rng(10, 0, || collide(marine, ship.id));
            assert_eq!(ship.descriptor_mut().stats.ship_info.crew_level, 16);
            assert_eq!(battle::get(ship.id).state.hits, 16);
            assert_eq!(battle::get(marine).state.life, 0);
        }
    })
}

#[test]
fn owner_death_kills_both_free_and_boarded_marines_without_rng() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let free = ship.launch();
            let boarded = ship.launch();
            collide(boarded, enemy.id);
            battle::get_mut(ship.id).state.hits = 0;
            battle::get_mut(ship.id).state.life = 1;
            battle::get_mut(ship.id).state.flags |= (FINITE_LIFE | NONSOLID) as u16;
            with_rng(9, 0, || {
                hooks::invoke_element(battle::get(free).state.pre.unwrap(), free)
            });
            assert_eq!(battle::get(free).state.life, 0);
            assert_eq!(battle::get(free).state.turn, 0);
            assert_eq!(
                battle::get(free).state.flags & (DISAPPEARING | NONSOLID) as u16,
                (DISAPPEARING | NONSOLID) as u16
            );
            with_rng(9, 0, || intruder(boarded));
            assert_eq!(battle::get(boarded).state.life, 0);
            assert_ne!(battle::get(boarded).state.flags & DISAPPEARING as u16, 0);
            assert_eq!(
                battle::get(boarded).state.pre.unwrap().id,
                "ships::races::orz_native::intruder_preprocess"
            );
        }
    })
}

#[test]
fn marine_thrust_restores_owner_state_and_inserts_preprocessed_five_color_ion_trail() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4500 };
            // Returning marine heads straight at its owner and ignores the enemy.
            battle::get_mut(marine).state.flags &= !(IGNORE_SIMILAR as u16);
            battle::get_mut(marine).state.turn = 0;
            ship.ship_mut().state.facing = 7;
            ship.ship_mut().state.status = (SPECIAL | SHIP_IN_GRAVITY_WELL) as u16;
            let preprocess = battle::get(marine).state.pre.unwrap();
            for (speed, trail) in [(8, true), (16, true), (24, true), (32, true), (32, false)] {
                let before = queued().len();
                with_rng(9, 0, || hooks::invoke_element(preprocess, marine));
                assert_eq!(
                    velocity_fields(&battle::get(marine).state.velocity),
                    velocity_toward(speed, 0)
                );
                assert_eq!(queued().len(), before + usize::from(trail));
                assert_eq!(ship.ship_mut().state.facing, 7);
                assert_eq!(
                    ship.ship_mut().state.status,
                    (SPECIAL | SHIP_IN_GRAVITY_WELL) as u16
                );
                assert_eq!(ship.descriptor_mut().stats.characteristics.max_thrust, 35);
                assert_eq!(
                    ship.descriptor_mut().stats.characteristics.thrust_increment,
                    5
                );
            }
            assert_eq!(
                battle::get(marine).state.thrust,
                (SHIP_AT_MAX_SPEED >> 6) as u8
            );
            let ion = battle::head().unwrap();
            assert_eq!(battle::get(ion).state.player, NEUTRAL_PLAYER_NUM as i16);
            assert_eq!(
                battle::get(ion).parent,
                uqm_engine::battle::Parent::Ship(ship.ship_id)
            );
            assert_eq!(
                battle::get(ion).state.flags,
                (APPEARING | FINITE_LIFE | NONSOLID | PRE_PROCESS) as u16
            );
            assert_eq!(battle::get(ion).state.life, 0);
            assert_eq!(battle::get(ion).state.thrust, 1);
            assert_eq!(battle::get(ion).state.color_cycle, 0);
            assert_eq!(battle::prim(ion).kind, POINT_PRIMITIVE);
            assert_eq!(
                (
                    battle::prim(ion).color.r,
                    battle::prim(ion).color.g,
                    battle::prim(ion).color.b
                ),
                (255, 173, 0)
            );
            assert_eq!(
                battle::get(ion).state.current.location.x,
                (4000 + i32::from(cosine(32, 8))) as i16
            );
            assert_eq!(
                battle::get(ion).state.current.location.y,
                (4500 + i32::from(sine(32, 8))) as i16
            );
            assert_eq!(
                battle::get(ion).state.next.location.y,
                battle::get(ion).state.current.location.y
            );
            let cycle = battle::get(ion).state.death.unwrap();
            for (index, rgb) in [
                (1, (255, 115, 0)),
                (2, (255, 24, 0)),
                (3, (222, 0, 0)),
                (4, (156, 0, 0)),
            ] {
                battle::get_mut(ion).state.flags |= DISAPPEARING as u16;
                with_rng(9, 0, || hooks::invoke_element(cycle, ion));
                assert_eq!(battle::get(ion).state.color_cycle, index);
                assert_eq!(battle::get(ion).state.life, 1);
                assert_eq!(battle::get(ion).state.flags & DISAPPEARING as u16, 0);
                assert_ne!(battle::get(ion).state.flags & CHANGING as u16, 0);
                assert_eq!(
                    (
                        battle::prim(ion).color.r,
                        battle::prim(ion).color.g,
                        battle::prim(ion).color.b
                    ),
                    rgb
                );
            }
            battle::get_mut(ion).state.life = 0;
            battle::get_mut(ion).state.flags |= DISAPPEARING as u16;
            with_rng(9, 0, || hooks::invoke_element(cycle, ion));
            assert_eq!(battle::get(ion).state.color_cycle, 5);
            assert_eq!(battle::get(ion).state.life, 0);
            assert_ne!(battle::get(ion).state.flags & DISAPPEARING as u16, 0);
        }
    })
}

#[test]
fn marine_collision_delay_precedes_tracking_and_half_circle_turn_uses_one_draw() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            let preprocess = battle::get(marine).state.pre.unwrap();
            battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4500 };
            battle::get_mut(marine).state.flags &= !(IGNORE_SIMILAR as u16);
            battle::get_mut(marine).state.turn = 0x85;
            battle::get_mut(marine).state.thrust = 7;
            let before = queued().len();
            for expected in (0x80..=0x84).rev() {
                with_rng(5, 0, || hooks::invoke_element(preprocess, marine));
                assert_eq!(battle::get(marine).state.turn, expected);
                assert_eq!(battle::get(marine).state.thrust, 7);
                assert_eq!(queued().len(), before);
                assert_eq!(velocity_fields(&battle::get(marine).state.velocity), [0; 9]);
            }
            battle::get_mut(marine).state.thrust = 0;
            for seed in 1..17 {
                battle::get_mut(marine).state.turn = 0x80;
                seed_random(seed);
                let step = ((random() as u8 & 1) as i32) * 2 - 1;
                with_rng(seed, 1, || hooks::invoke_element(preprocess, marine));
                assert_eq!(
                    battle::get(marine).state.turn,
                    (normalize_facing(8 + step) << 4) as u8
                );
                assert_eq!(queued().len(), before);
            }
        }
    })
}

#[test]
fn marine_prediction_uses_wrapped_distance_but_unwrapped_future_position_with_size_casts() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            let preprocess = battle::get(marine).state.pre.unwrap();
            battle::get_mut(marine).state.flags &= !(IGNORE_SIMILAR as u16);
            for (marine_x, owner_x) in [(8000, 100), (-30000, 30000), (30000, -30000)] {
                battle::get_mut(marine).state.current.location = Point {
                    x: marine_x,
                    y: 4000,
                };
                ship.at(owner_x, 4000);
                battle::get_mut(marine).state.turn = 0;
                battle::get_mut(marine).state.thrust = 0;
                let desired = normalize_facing(angle_to_facing(i32::from(arctan(
                    (i32::from(owner_x) - i32::from(marine_x)) as i16,
                    0,
                ))));
                assert!(desired == 4 || desired == 12);
                with_rng(4, 0, || hooks::invoke_element(preprocess, marine));
                let expected = if desired == 4 { 1 } else { 15 };
                assert_eq!(battle::get(marine).state.turn, expected << 4);
            }
            ship.at(4000, 4000);
            battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4500 };
            uqm_modes::battle::velocity::set_velocity_vector(
                &mut battle::get_mut(ship.id).state.velocity,
                64,
                4,
            );
            battle::get_mut(marine).state.turn = 0;
            with_rng(4, 0, || hooks::invoke_element(preprocess, marine));
            // floor(500 / 64) = 7 turns of eastward target movement.
            assert_eq!(battle::get(marine).state.turn, 0x10);
        }
    })
}

#[test]
fn marine_gravity_avoidance_uses_mass_threshold_distance_and_one_draw_for_head_on() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4000 };
            let planet_h = crate::battle_context::with(|cx| cx.alloc_element()).unwrap();
            let planet = planet_h;
            battle::get_mut(planet).state.mass = 101;
            battle::get_mut(planet).state.current.location = Point { x: 4100, y: 4000 };
            battle::put(planet_h);
            let face = normalize_facing(angle_to_facing(i32::from(arctan(100, 0))));
            let preprocess = battle::get(marine).state.pre.unwrap();
            let before = queued().len();
            for seed in 1..17 {
                battle::get_mut(marine).state.turn = (face << 4) as u8;
                battle::get_mut(marine).state.thrust = 0;
                uqm_modes::battle::velocity::set_velocity_vector(
                    &mut battle::get_mut(marine).state.velocity,
                    8,
                    face,
                );
                seed_random(seed);
                let step = ((random() as i16 & 1) as i32) * 2 - 1;
                with_rng(seed, 1, || hooks::invoke_element(preprocess, marine));
                assert_eq!(
                    battle::get(marine).state.turn,
                    (normalize_facing(i32::from(face) + step) << 4) as u8
                );
                assert_ne!(
                    battle::get(marine).state.thrust & (SHIP_IN_GRAVITY_WELL >> 6) as u8,
                    0
                );
                assert_eq!(queued().len(), before);
            }
            for (distance, in_well) in [(1020, true), (1021, false)] {
                battle::get_mut(planet).state.current.location.x = 4000 + distance;
                battle::get_mut(marine).state.turn = (face << 4) as u8;
                battle::get_mut(marine).state.thrust = 0;
                let draws = usize::from(in_well);
                with_rng(3, draws, || hooks::invoke_element(preprocess, marine));
                assert_eq!(
                    battle::get(marine).state.thrust & (SHIP_IN_GRAVITY_WELL >> 6) as u8 != 0,
                    in_well
                );
            }
        }
    })
}

#[test]
fn ai_turret_half_circle_consumes_trackship_draw_then_its_own_tie_break() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            let turret = ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4000, 4500);
            battle::get_mut(turret).state.current.location = Point { x: 4000, y: 4000 };
            ship.ship_mut().state.special_counter = 2;
            ship.ship_mut().state.weapon_counter = 1;
            ship.ship_mut().state.facing = 0;
            for seed in 1..33 {
                battle::get_mut(turret).state.turn = 0;
                battle::get_mut(turret).state.thrust = 0;
                battle::get_mut(turret).target = None;
                ship.ship_mut().state.input = 0;
                let mut concerns: [Concern; 4] = [Concern::default(); 4];
                concerns[ENEMY_SHIP_INDEX as usize].object = Some(enemy.id);
                seed_random(seed);
                random();
                let second_bit = random() as u8 & 1;
                with_rng(seed, 2, || intelligence(&mut ship, &mut concerns));
                assert_eq!(
                    ship.ship_mut().state.input,
                    (SPECIAL | if second_bit == 0 { RIGHT } else { LEFT }) as u8
                );
                assert_eq!(battle::get(turret).state.turn, 0);
                assert_eq!(battle::get(turret).target, Some(enemy.id));
            }
        }
    })
}

#[test]
fn ai_launch_budget_obeys_crew_point_defense_maneuverability_turn_and_marine_count() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let a = ship.launch();
            let b = ship.launch();
            let turret = battle::succ(ship.id).unwrap();
            battle::get_mut(turret).state.turn = 1;
            ship.ship_mut().state.weapon_counter = 1;
            for (counter, crew, defense, maneuver, turn, active, expected) in [
                (0, 5, false, 24, 13, 2, true),
                (0, 5, false, 25, 13, 2, false),
                (0, 5, false, 25, 12, 2, true),
                (0, 5, false, 25, 13, 1, true),
                (0, 4, false, 0, 1, 1, false),
                (0, 5, true, 0, 1, 1, false),
                (2, 5, false, 0, 1, 1, false),
            ] {
                ship.ship_mut().state.special_counter = counter;
                ship.ship_mut().state.input = SPECIAL as u8;
                ship.descriptor_mut().stats.ship_info.crew_level = crew;
                enemy.descriptor_mut().stats.ship_info.ship_flags =
                    if defense { POINT_DEFENSE as u16 } else { 0 };
                enemy.descriptor_mut().stats.intelligence.maneuverability = maneuver;
                battle::get_mut(a).state.life = 1;
                battle::get_mut(b).state.life = u16::from(active == 2);
                let mut concerns: [Concern; 4] = [Concern::default(); 4];
                concerns[ENEMY_SHIP_INDEX as usize] = Concern {
                    object: Some(enemy.id),
                    facing: 0,
                    which_turn: turn,
                    movement: MOVEMENT_STATE_ENTICE,
                };
                with_rng(2, 0, || intelligence(&mut ship, &mut concerns));
                assert_eq!(
                    ship.ship_mut().state.input,
                    if expected {
                        (SPECIAL | WEAPON) as u8
                    } else {
                        0
                    }
                );
            }
            ship.ship_mut().state.special_counter = 1;
            ship.ship_mut().state.input = (SPECIAL | LEFT) as u8;
            let mut concerns: [Concern; 4] = [Concern::default(); 4];
            concerns[ENEMY_SHIP_INDEX as usize].object = Some(enemy.id);
            with_rng(2, 0, || intelligence(&mut ship, &mut concerns));
            assert_eq!(ship.ship_mut().state.input, (SPECIAL | LEFT) as u8);
            concerns[ENEMY_SHIP_INDEX as usize].object = None;
            with_rng(2, 0, || intelligence(&mut ship, &mut concerns));
            assert_eq!(ship.ship_mut().state.input, LEFT as u8);
        }
    })
}

#[test]
fn ai_entice_coasting_clears_hull_turn_only_at_c_angle_boundaries() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            let turret = ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            battle::get_mut(turret).state.turn = 1;
            ship.ship_mut().state.special_counter = 2;
            ship.ship_mut().state.weapon_counter = 1;
            let direction = arctan(500, 0);
            for (difference, turn, thrust, fast, expected_clear) in [
                (11, 23, false, true, false),
                (12, 23, false, true, true),
                (51, 23, false, true, true),
                (52, 23, false, true, false),
                (53, 23, false, true, false),
                (32, 24, false, true, false),
                (32, 23, true, true, false),
                (32, 23, false, false, false),
            ] {
                battle::get_mut(ship.id).state.velocity.travel_angle =
                    ((u32::from(direction) + difference) & 63) as u16;
                ship.ship_mut().state.status = if fast { SHIP_AT_MAX_SPEED as u16 } else { 0 };
                ship.ship_mut().state.input = (LEFT | if thrust { THRUST } else { 0 }) as u8;
                let mut concerns: [Concern; 4] = [Concern::default(); 4];
                concerns[ENEMY_SHIP_INDEX as usize] = Concern {
                    object: Some(enemy.id),
                    facing: 0,
                    which_turn: turn,
                    movement: MOVEMENT_STATE_ENTICE,
                };
                with_rng(2, 0, || intelligence(&mut ship, &mut concerns));
                assert_eq!(
                    ship.ship_mut().state.input & LEFT as u8 == 0,
                    expected_clear
                );
            }
        }
    })
}

#[test]
fn exhausted_queue_preserves_weapon_return_count_and_still_rotates_turret() {
    battle_context::run(|_| {
        let _battle = Battle::new(2);
        {
            let mut ship = orz(&_battle, 0);
            let turret = ship.install_turret();
            ship.ship_mut().state.status = (SPECIAL | LEFT) as u16;
            let mut out = Some(ship.id);
            with_rng(6, 0, || {
                assert_eq!(
                    {
                        out = ship.weapon_handles(1)[0];
                        1
                    },
                    1
                )
            });
            assert!(out.is_none());
            assert_eq!(battle::get(turret).state.turn, 4);
            assert_eq!(battle::get(turret).state.thrust, 255);
            assert_eq!(queued(), vec![ship.id, turret]);
        }
    })
}

#[test]
fn failed_initial_turret_allocation_does_not_change_ship_or_counters() {
    battle_context::run(|_| {
        let _battle = Battle::new(1);
        {
            let mut ship = orz(&_battle, 0);
            battle::get_mut(ship.id).state.flags |= APPEARING as u16;
            ship.ship_mut().state.weapon_counter = 7;
            ship.ship_mut().state.special_counter = 9;
            with_rng(4, 0, || ship.preprocess());
            assert_eq!(queued(), vec![ship.id]);
            assert_eq!(
                battle::get(ship.id).state.flags,
                (PLAYER_SHIP | APPEARING) as u16
            );
            assert_eq!(ship.ship_mut().state.weapon_counter, 7);
            assert_eq!(ship.ship_mut().state.special_counter, 9);
        }
    })
}

#[test]
fn failed_replacement_and_marine_allocation_leave_crew_and_special_budget_untouched() {
    battle_context::run(|_| {
        for capacity in [3, 4] {
            let _battle = Battle::new(capacity);
            {
                let mut ship = orz(&_battle, 0);
                let old = ship.install_turret();
                let mut enemy = orz(&_battle, 1);
                enemy.at(4500, 4000);
                ship.ship_mut().state.status = (SPECIAL | WEAPON) as u16;
                battle::get_mut(old).state.life = 0;
                // Facing 0 when replacement allocation fails; facing 0's angle when it succeeds.
                with_rng(3, 0, || {
                    hooks::invoke_element(battle::get(old).state.post.unwrap(), old)
                });
                assert_eq!(ship.descriptor_mut().stats.ship_info.crew_level, 16);
                assert_eq!(battle::get(ship.id).state.hits, 16);
                assert_eq!(ship.ship_mut().state.special_counter, 0);
                assert_eq!(battle::prim(old).kind, EMPTY_PRIMITIVE);
                assert_eq!(queued().len(), capacity as usize);
                assert_eq!(
                    battle::get(ship.id).target,
                    Some(enemy.id),
                    "tracking eligibility runs before failed marine allocation"
                );
            }
        }
    })
}

#[test]
fn failed_muzzle_flash_allocation_does_not_recoil_and_failed_ion_allocation_still_thrusts() {
    battle_context::run(|_| {
        {
            let _battle = Battle::new(4);
            {
                let mut ship = orz(&_battle, 0);
                ship.install_turret();
                ship.ship_mut().state.status = WEAPON as u16;
                let h = ship.missile();
                battle::put(h);
                let turret = ship.tick_turret();
                assert_eq!(queued().len(), 3);
                assert_eq!(
                    (
                        battle::get(turret).state.current.location.x,
                        battle::get(turret).state.current.location.y
                    ),
                    (4000, 4000)
                );
                assert_eq!({ battle::tail() }, Some(h));
            }
        }
        {
            let _battle = Battle::new(5);
            {
                let mut ship = orz(&_battle, 0);
                ship.install_turret();
                let mut enemy = orz(&_battle, 1);
                enemy.at(4500, 4000);
                let marine = ship.launch();
                let filler = crate::battle_context::with(|cx| cx.alloc_element()).unwrap();
                battle::put(filler);
                battle::get_mut(marine).state.flags &= !(IGNORE_SIMILAR as u16);
                battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4500 };
                battle::get_mut(marine).state.turn = 0;
                let before = queued();
                with_rng(1, 0, || {
                    hooks::invoke_element(battle::get(marine).state.pre.unwrap(), marine)
                });
                assert_eq!(queued(), before);
                assert_eq!(
                    velocity_fields(&battle::get(marine).state.velocity),
                    velocity_toward(8, 0)
                );
                assert_eq!(ship.descriptor_mut().stats.characteristics.max_thrust, 35);
                assert_eq!(
                    ship.descriptor_mut().stats.characteristics.thrust_increment,
                    5
                );
            }
        }
    })
}

#[test]
fn marine_prefers_visible_enemy_then_returns_to_visible_owner_or_keeps_heading() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            enemy.at(4500, 4500);
            battle::get_mut(marine).state.current.location = Point { x: 4000, y: 4500 };
            let preprocess = battle::get(marine).state.pre.unwrap();
            for (enemy_visible, owner_visible, expected_facing, returning) in [
                (true, true, 1, false),
                (false, true, 0, true),
                (false, false, 0, false),
            ] {
                battle::prim_mut(enemy.id).kind = if enemy_visible {
                    STAMP_PRIMITIVE
                } else {
                    EMPTY_PRIMITIVE
                };
                battle::prim_mut(ship.id).kind = if owner_visible {
                    STAMP_PRIMITIVE
                } else {
                    EMPTY_PRIMITIVE
                };
                battle::get_mut(marine).state.flags = (IGNORE_SIMILAR | CREW_OBJECT) as u16;
                battle::get_mut(marine).state.turn = 0;
                battle::get_mut(marine).state.thrust = 0;
                battle::get_mut(marine).state.velocity = VelocityDesc::new();
                battle::get_mut(marine).state.next.image.frame = ship.frame(2, 20);
                let before = queued().len();
                with_rng(8, 0, || hooks::invoke_element(preprocess, marine));
                assert_eq!(battle::get(marine).state.turn, expected_facing << 4);
                assert_eq!(
                    battle::get(marine).state.flags & IGNORE_SIMILAR as u16 == 0,
                    returning
                );
                assert_eq!(
                    battle::get(marine).state.next.image.frame.raw(),
                    ship.raw_frame(2, if returning { 21 } else { 20 })
                );
                assert_eq!(queued().len(), before + usize::from(returning));
                assert_eq!(
                    velocity_fields(&battle::get(marine).state.velocity),
                    if returning {
                        velocity_toward(8, 0)
                    } else {
                        [0; 9]
                    }
                );
            }
        }
    })
}

#[test]
fn marine_without_target_clears_stale_gravity_and_decelerates_only_when_overspeed() {
    battle_context::run(|_| {
        let _battle = Battle::new(128);
        {
            let mut ship = orz(&_battle, 0);
            ship.install_turret();
            let mut enemy = orz(&_battle, 1);
            enemy.at(4500, 4000);
            let marine = ship.launch();
            battle::prim_mut(ship.id).kind = EMPTY_PRIMITIVE;
            battle::prim_mut(enemy.id).kind = EMPTY_PRIMITIVE;
            let preprocess = battle::get(marine).state.pre.unwrap();
            for overspeed in [false, true] {
                battle::get_mut(marine).state.turn = 0;
                battle::get_mut(marine).state.thrust = ((SHIP_IN_GRAVITY_WELL
                    | if overspeed { SHIP_BEYOND_MAX_SPEED } else { 0 })
                    >> 6) as u8;
                uqm_modes::battle::velocity::set_velocity_vector(
                    &mut battle::get_mut(marine).state.velocity,
                    40,
                    8,
                );
                let before = queued().len();
                with_rng(9, 0, || hooks::invoke_element(preprocess, marine));
                assert_eq!(
                    battle::get(marine).state.thrust & (SHIP_IN_GRAVITY_WELL >> 6) as u8,
                    0
                );
                assert_eq!(battle::get(marine).state.turn, 0);
                assert_eq!(
                    velocity_fields(&battle::get(marine).state.velocity),
                    velocity_toward(if overspeed { 32 } else { 40 }, 8)
                );
                assert_eq!(queued().len(), before + usize::from(overspeed));
                assert_eq!(ship.ship_mut().state.facing, 0);
                assert_eq!(ship.descriptor_mut().stats.characteristics.max_thrust, 35);
            }
        }
    })
}

#[path = "support/hooks.rs"]
mod hooks;
