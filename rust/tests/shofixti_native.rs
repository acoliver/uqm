//! Exercise Shofixti's live callbacks against the linked engine.
#![forbid(unsafe_code)]
use crate::battle_context::random;
use crate::battle_context::seed_random;
use uqm_content::ships::races::{intruder_preprocess, marine_collision};
use uqm_engine::battle::ai_constants::FIRES_FORE;
use uqm_engine::battle::ai_constants::IGNORE_SIMILAR;
use uqm_engine::battle::ai_constants::SPECIAL;
use uqm_engine::battle::ai_constants::WEAPON;
use uqm_engine::battle::flags::APPEARING;
use uqm_engine::battle::flags::CHANGING;
use uqm_engine::battle::flags::COLLISION;
use uqm_engine::battle::flags::DISAPPEARING;
use uqm_engine::battle::flags::FINITE_LIFE;
use uqm_engine::battle::flags::NONSOLID;
use uqm_engine::battle::flags::STAMPFILL_PRIMITIVE;
use uqm_engine::battle::Concern;
use uqm_engine::battle::ElementId;
use uqm_engine::battle::EMPTY_PRIMITIVE;
use uqm_engine::graphics::geometry::Color;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::input_port::frames::KEY_WEAPON;
use uqm_engine::math::velocity::VELOCITY_SHIFT;
use uqm_engine::species::species_id::SPECIES_ID_NO_ID;
use uqm_engine::species::species_id::SPECIES_ID_SHOFIXTI_ID;
use uqm_engine::world::activity::activity_flags::CHECK_ABORT;
use uqm_engine::world::activity::activity_flags::IN_BATTLE;
use uqm_engine::world::activity::activity_kinds::IN_ENCOUNTER;
use uqm_engine::world::activity::activity_kinds::SUPER_MELEE;
use uqm_modes::supermelee::native::battle_picker::live::FleetSelection;
#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;

use uqm_content::ships::native::{cosine, facing_to_angle, sine};
use uqm_modes::battle::tactrans_native::reset_winner;

struct Battle {
    inner: battle::Battle,
    globals: uqm_engine::WorldData,
    counters: [u8; 2],
}
impl Battle {
    fn new(capacity: u16) -> Self {
        let globals = crate::battle_context::with(|cx| cx.world.data);
        let counters = crate::battle_context::with(|cx| cx.b.counters);
        let inner = battle::Battle::new(capacity);
        crate::battle_context::with(|cx| cx.world.set_activity(IN_ENCOUNTER as _));
        crate::battle_context::with(|cx| uqm_engine::state::ffi::rust_init_game_state(cx.world));
        set_recruited(true);
        crate::battle_context::with(|cx| cx.b.counters = [10, 10]);
        crate::battle_context::with(|cx| reset_winner(cx.kernel));
        Self {
            inner,
            globals,
            counters,
        }
    }
}
impl Drop for Battle {
    fn drop(&mut self) {
        crate::battle_context::with(|cx| reset_winner(cx.kernel));
        crate::battle_context::with(|cx| cx.world.data = self.globals);
        crate::battle_context::with(|cx| cx.b.counters = self.counters);
    }
}

fn set_recruited(value: bool) {
    crate::battle_context::with(|cx| {
        cx.world
            .set_story_state(uqm_engine::StoryKey::SHOFIXTI_RECRUITED, u32::from(value))
    });
}

use battle::FrameSet;
use battle::PoolShip;
struct Ship<'a> {
    inner: battle::Ship<'a>,
    id: ElementId,
    ship_frames: FrameSet,
    weapon_frames: FrameSet,
    special_frames: FrameSet,
    captain: FrameSet,
}
impl<'a> Ship<'a> {
    fn new(battle: &'a Battle, player: i16) -> Self {
        let mut inner = battle::Ship::new(&battle.inner, SPECIES_ID_SHOFIXTI_ID, player);
        let id = inner.id;
        let ship_frames = FrameSet::new(16);
        let weapon_frames = FrameSet::new(16);
        let special_frames = FrameSet::new(10);
        let captain = FrameSet::new(20);
        let mut desc = inner.descriptor_mut();
        desc.ship_data.ship = ship_frames.array();
        desc.ship_data.weapon = weapon_frames.array();
        desc.ship_data.special = special_frames.array();
        desc.ship_data.captain_control.special = captain.selection(14);
        drop(desc);
        let frames = inner.frame_set(0);
        let mut el = inner.element_mut();
        el.state.current.image.frames = frames;
        el.state.current.image.frame = ship_frames.selection(0);
        el.state.next = el.state.current.clone();
        el.intersect_control.intersect_stamp.frame = ship_frames.frame(0);
        el.intersect_control.end_point = Point { x: 1000, y: 1000 };
        el.intersect_control.intersect_stamp.origin = Point { x: 1000, y: 1000 };
        Self {
            inner,
            id,
            ship_frames,
            weapon_frames,
            special_frames,
            captain,
        }
    }

    fn fire(&mut self, out: &mut [Option<ElementId>]) -> u16 {
        crate::battle_context::with(|cx| {
            let origin = cx.weapon_origin(self.inner.id);
            let weapons = cx.spawn_weapons(self.inner.ship_id, origin);
            for (slot, weapon) in out.iter_mut().zip(&weapons) {
                *slot = *weapon;
            }
            weapons.len() as u16
        })
    }
    fn ai(&mut self, concerns: &mut [Concern; 5]) {
        let mut subject = self.inner.subject();
        self.inner
            .intelligence_subject(&mut subject, &mut concerns[..4], "");
    }
    fn arm(&mut self) -> Option<uqm_engine::battle::ElementHook> {
        self.inner
            .descriptor_mut()
            .ship_data
            .captain_control
            .special = self.captain.selection(16);
        self.inner.ship_mut().state.old_status = 0;
        self.inner.ship_mut().state.status = SPECIAL as u16;
        let old = battle::tail();
        self.inner.postprocess();
        if old == battle::tail() {
            None
        } else {
            battle::get(battle::tail().unwrap_or_else(|| panic!("queued element")))
                .state
                .death
        }
    }
}
fn core(callback: uqm_engine::battle::ElementFn, element: ElementId) {
    let id = element;
    crate::battle_context::with(|cx| callback(cx, id));
}

fn rgba(c: Color) -> (u8, u8, u8, u8) {
    (c.r, c.g, c.b, c.a)
}
fn with_rng<T>(seed: u32, draws: usize, action: impl FnOnce() -> T) -> T {
    seed_random(seed);
    for _ in 0..draws {
        random();
    }
    let expected = random();
    seed_random(seed);
    let result = action();
    assert_eq!(random(), expected, "seed {seed}: expected {draws} draws");
    result
}
fn object<'a>(
    battle: &'a Battle,
    flags: u16,
    mass: u8,
    hp: u16,
    dx: i32,
    dy: i32,
) -> battle::Object<'a> {
    let object = battle::Object::new(&battle.inner);
    let e = object.id;
    battle::get_mut(e).state.flags = flags;
    battle::get_mut(e).state.player = -1;
    battle::get_mut(e).state.life = 50;
    battle::get_mut(e).state.hits = hp;
    battle::get_mut(e).state.mass = mass;
    battle::get_mut(e).state.next.location = Point {
        x: (4000 + dx) as i16,
        y: (4000 + dy) as i16,
    };
    battle::put(e);
    object
}

#[test]
fn complete_descriptor_and_damaged_tanaka_katana_variant_are_fresh_each_call() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        for (activity, recruited, damaged) in [
            (0, false, false),
            (0x102, false, true),
            (2, true, false),
            (2, false, true),
            (0, false, false),
        ] {
            crate::battle_context::with(|cx| cx.world.set_activity(activity));
            set_recruited(recruited);
            let mut original = battle::descriptor(SPECIES_ID_SHOFIXTI_ID);
            let d = &original;
            assert_eq!(d.stats.ship_info.ship_flags, FIRES_FORE as u16);
            assert_eq!(d.stats.ship_info.ship_cost, 5);
            assert_eq!(
                (
                    d.stats.ship_info.crew_level,
                    d.stats.ship_info.max_crew,
                    d.stats.ship_info.energy_level,
                    d.stats.ship_info.max_energy
                ),
                (6, 6, 4, 4)
            );
            assert_eq!(d.resources.strings.unwrap(), c"ship.shofixti.text");
            assert_eq!(d.resources.icons.unwrap(), c"ship.shofixti.icons");
            assert_eq!(d.resources.melee_icon.unwrap(), c"ship.shofixti.meleeicons");
            assert!(
                d.stats.ship_info.race_strings.is_none()
                    && d.stats.ship_info.icons.is_null()
                    && d.stats.ship_info.melee_icon.is_null()
            );
            assert_eq!(
                (d.fleet.strength, d.fleet.known_loc.x, d.fleet.known_loc.y),
                (0, 0, "")
            );
            let c = d.stats.characteristics;
            assert_eq!(
                (
                    c.max_thrust,
                    c.thrust_increment,
                    c.turn_wait,
                    c.thrust_wait,
                    c.weapon_wait
                ),
                if damaged {
                    (8, 4, 4, 3, 10)
                } else {
                    (35, 5, 1, 0, 3)
                }
            );
            assert_eq!(
                (
                    c.energy_regeneration,
                    c.energy_wait,
                    c.weapon_energy_cost,
                    c.special_energy_cost,
                    c.special_wait,
                    c.ship_mass
                ),
                (1, 9, 1, 0, 0, 1)
            );
            for (i, size) in ["large", "medium", "small"].iter().enumerate() {
                let scout = if damaged { "oldscout" } else { "scout" };
                assert_eq!(
                    d.resources.ship[i].unwrap().to_str().unwrap(),
                    format!("ship.shofixti.graphics.{scout}.{size}")
                );
                assert_eq!(
                    d.resources.weapon[i].unwrap().to_str().unwrap(),
                    format!("ship.shofixti.graphics.missile.{size}")
                );
                if damaged {
                    assert!(d.resources.special[i].is_none());
                } else {
                    assert_eq!(
                        d.resources.special[i].unwrap().to_str().unwrap(),
                        format!("ship.shofixti.graphics.destruct.{size}")
                    );
                }
                assert!(
                    d.ship_data.ship.view(i).is_absent()
                        && d.ship_data.weapon.view(i).is_absent()
                        && d.ship_data.special.view(i).is_absent()
                );
            }
            assert_eq!(
                d.resources.captain.unwrap(),
                if damaged {
                    c"ship.shofixti.graphics.oldcaptain"
                } else {
                    c"ship.shofixti.graphics.captain"
                }
            );
            let cap = &d.ship_data.captain_control;
            assert!(
                cap.background.is_null()
                    && cap.turn.is_null()
                    && cap.thrust.is_null()
                    && cap.weapon.is_null()
                    && cap.special.is_absent()
            );
            assert_eq!(d.resources.victory.unwrap(), c"ship.shofixti.ditty");
            assert_eq!(d.resources.sounds.unwrap(), c"ship.shofixti.sounds");
            assert!(d.ship_data.victory_ditty.is_null() && d.ship_data.ship_sounds.is_none());
            assert_eq!(
                (
                    d.stats.intelligence.maneuverability,
                    d.stats.intelligence.weapon_range
                ),
                (0, 960)
            );
            assert!(d.callbacks()[4] != "" && d.callbacks()[2] != "" && d.callbacks()[3] != "");
            assert!(d.callbacks()[1] == "" && d.callbacks()[0] == "");
            original.stats.characteristics.max_thrust = 999;
            original.stats.ship_info.crew_level = 0;
            original.race_callbacks.post = uqm_engine::battle::Selection::Disabled;
            let fresh = battle::descriptor(SPECIES_ID_SHOFIXTI_ID);
            assert_eq!(fresh.stats.ship_info.crew_level, 6);
            assert_ne!(fresh.callbacks()[2], "");
        }
    })
}

#[test]
fn darts_use_next_location_exact_facing_offset_speed_and_failure_count() {
    battle_context::run(|_| {
        let _battle = Battle::new(2);
        let mut ship = Ship::new(&_battle, 1);
        for facing in [0, 4, 7, 15, u16::MAX] {
            ship.inner.ship_mut().state.facing = facing;
            battle::get_mut(ship.id).state.next.location = Point {
                x: i16::MAX - 5,
                y: i16::MIN + 5,
            };
            let mut out: Option<ElementId> = None;
            with_rng(31, 0, || {
                assert_eq!(ship.fire(std::slice::from_mut(&mut out)), 1)
            });
            assert!(out.is_some());
            let dart = out.unwrap();
            assert_eq!(
                battle::get(dart).state.flags,
                (APPEARING | FINITE_LIFE | IGNORE_SIMILAR) as u16
            );
            assert_eq!(
                (
                    battle::get(dart).state.life,
                    battle::get(dart).state.hits,
                    battle::get(dart).state.mass,
                    battle::get(dart).state.thrust
                ),
                (10, 1, 1, 1)
            );
            assert_eq!(battle::get(dart).state.player, 1);
            assert_eq!(
                (battle::get(dart).state.current.image.frame.raw()).index(),
                facing % 16
            );
            assert_eq!(
                battle::get(dart).state.current.image.frame.raw(),
                ship.weapon_frames.frame((facing % 16) as usize)
            );
            assert_eq!(
                battle::get(dart).state.current.image.frames,
                ship.inner.frame_set(1)
            );
            assert!(
                battle::get(dart).state.pre.is_none()
                    && battle::get(dart).state.post.is_none()
                    && battle::get(dart).state.death.is_none()
                    && battle::get(dart).state.collide.is_some()
            );
            assert!(battle::get(dart).parent == uqm_engine::battle::Parent::None);
            let angle = facing_to_angle(facing as i32) as u16;
            let vx = cosine(angle as i32, 96 << VELOCITY_SHIFT);
            let vy = sine(angle as i32, 96 << VELOCITY_SHIFT);
            let (velocity_x, velocity_y) =
                (battle::get(dart).state.velocity).get_current_components();
            let (x, y) = (velocity_x as i16, velocity_y as i16);
            assert_eq!((x, y), (vx, vy));
            let origin_x = ((i32::from(i16::MAX) - 5) + i32::from(cosine(angle as i32, 60))) as i16;
            let origin_y = ((i32::from(i16::MIN) + 5) + i32::from(sine(angle as i32, 60))) as i16;
            assert_eq!(
                battle::get(dart).state.current.location.x,
                origin_x.wrapping_sub(vx >> VELOCITY_SHIFT)
            );
            assert_eq!(
                battle::get(dart).state.current.location.y,
                origin_y.wrapping_sub(vy >> VELOCITY_SHIFT)
            );
            let mut failure = Some(ship.id);
            with_rng(31, 0, || {
                assert_eq!(ship.fire(std::slice::from_mut(&mut failure)), 1)
            });
            assert!(failure.is_none());
            battle_context::dispose(dart);
        }
    })
}

#[test]
fn glory_ai_toggles_the_switch_and_checks_all_deterministic_threat_branches() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        let mut ship = Ship::new(&_battle, "");
        let enemy = Ship::new(&_battle, 1);
        let mut concerns: [Concern; 5] = [Concern::default(); 5];
        for (remaining, enemy_turn, immediate, crew, special_available, start, counter, expected) in [
            (6, 5, false, 6, true, false, 0, true),
            (6, 5, false, 6, true, true, 0, false),
            (6, 5, false, 6, true, true, 1, true),
            (6, 5, false, 6, true, false, 1, false),
            (5, 4, false, 6, true, false, 0, true),
            (5, 5, false, 6, true, false, 0, false),
            (5, 5, true, 1, true, false, 0, true),
            (5, 5, true, 2, true, false, 0, false),
            (6, 4, true, 1, false, false, 0, false),
        ] {
            ship.inner
                .descriptor_mut()
                .ship_data
                .captain_control
                .special = ship.captain.selection(20 - remaining);
            ship.inner.descriptor_mut().ship_data.special = if special_available {
                ship.special_frames.array()
            } else {
                uqm_engine::battle::frames::FrameArray::EMPTY
            };
            ship.inner.ship_mut().state.input =
                WEAPON as u8 | if start { SPECIAL as u8 } else { 0 };
            ship.inner.ship_mut().state.special_counter = counter;
            battle::get_mut(ship.id).state.hits = crew;
            battle::get_mut(enemy.id).state.current.location = Point { x: 6000, y: 6000 };
            battle::get_mut(enemy.id).state.mass = 0;
            concerns[0].object = Some(enemy.id);
            concerns[0].which_turn = enemy_turn;
            concerns[2].object = if immediate { Some(enemy.id) } else { None };
            with_rng(88, 0, || ship.ai(&mut concerns));
            assert_eq!(
                ship.inner.ship_mut().state.input & WEAPON as u8,
                0,
                "shared AI runs even during special cooldown"
            );
            assert_eq!(ship.inner.ship_mut().state.input & SPECIAL as u8 != 0, expected, "remaining {remaining}, turn {enemy_turn}, immediate {immediate}, crew {crew}, start {start}, counter {counter}");
        }
    })
}

#[test]
fn glory_ai_intercept_damage_and_random_parity_short_circuit_exactly() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        let mut ship = Ship::new(&_battle, "");
        let mut threat = Ship::new(&_battle, 1);
        ship.ship_frames.make_opaque();
        threat.ship_frames.make_opaque();
        ship.inner
            .descriptor_mut()
            .ship_data
            .captain_control
            .special = ship.captain.selection(15);
        battle::get_mut(threat.id).state.flags = 0;
        assert_ne!(
            battle::plot_intercept(threat.id, ship.id, 2, ""),
            0,
            "opaque overlapping frames must intercept"
        );
        let mut concerns: [Concern; 5] = [Concern::default(); 5];
        concerns[2].object = Some(threat.id);
        for seed in 1..32 {
            seed_random(seed);
            let parity = random() & 1 != 0;
            battle::get_mut(threat.id).state.mass = 6;
            ship.inner.ship_mut().state.input = 0;
            with_rng(seed, 1, || ship.ai(&mut concerns));
            assert_eq!(
                ship.inner.ship_mut().state.input & SPECIAL as u8 != 0,
                parity
            );
            battle::get_mut(threat.id).state.mass = 5;
            ship.inner.ship_mut().state.input = 0;
            with_rng(seed, 0, || ship.ai(&mut concerns));
            assert_eq!(ship.inner.ship_mut().state.input & SPECIAL as u8, "");
        }
        battle::get_mut(threat.id).state.current.location.x += 500;
        battle::get_mut(threat.id).state.mass = 255;
        assert_eq!(battle::plot_intercept(threat.id, ship.id, 2, ""), "");
        with_rng(55, 0, || ship.ai(&mut concerns));
        assert_eq!(ship.inner.ship_mut().state.input & SPECIAL as u8, "");
    })
}

#[test]
fn both_switch_edges_advance_and_only_the_third_remaining_frame_detonates() {
    battle_context::run(|_| {
        let _battle = Battle::new(16);
        let mut ship = Ship::new(&_battle, "");

        for (old, current, index) in [
            (0, 0, 14),
            (0, SPECIAL as u16, 15),
            (SPECIAL as u16, SPECIAL as u16, 15),
            (SPECIAL as u16, 0, 16),
            (0, SPECIAL as u16, 17),
        ] {
            ship.inner.ship_mut().state.old_status = old;
            ship.inner.ship_mut().state.status = current;
            with_rng(11, 0, || ship.inner.postprocess());
            assert_eq!(
                (ship
                    .inner
                    .descriptor_mut()
                    .ship_data
                    .captain_control
                    .special
                    .raw())
                .index(),
                index
            );
            assert_eq!(
                battle::get(ship.id).state.hits,
                if index == 17 { 0 } else { 6 }
            );
        }
        let deferred = battle::tail().unwrap();
        assert_ne!(deferred, ship.id);
        assert_eq!(
            battle::get(deferred).state.flags,
            (APPEARING | NONSOLID | FINITE_LIFE) as u16
        );
        assert_eq!(battle::get(deferred).state.life, "");
        assert_eq!(battle::get(deferred).parent, battle::get(ship.id).parent);
        assert_eq!(
            (
                battle::get(deferred).state.next.location.x,
                battle::get(deferred).state.next.location.y
            ),
            (4000, 4000)
        );
        assert!(
            battle::get(deferred).target.is_none() && battle::get(deferred).state.death.is_some()
        );
        assert_eq!(ship.inner.descriptor_mut().stats.ship_info.crew_level, "");
        assert_eq!(battle::get(ship.id).state.life, "");
        assert_ne!(battle::get(ship.id).state.flags & NONSOLID as u16, "");
        assert!(battle::get(ship.id).state.death.is_some());
    })
}

#[test]
fn deferred_glory_damage_obeys_solidity_marine_identity_radius_and_gravity() {
    battle_context::run(|_| {
        let _battle = Battle::new(64);
        let mut ship = Ship::new(&_battle, "");
        let mut enemy = Ship::new(&_battle, 1);
        enemy.inner.descriptor_mut().stats.ship_info.max_crew = 50;
        enemy.inner.descriptor_mut().stats.ship_info.crew_level = 50;
        battle::get_mut(enemy.id).state.hits = 50;
        let mut objects = Vec::new();
        for (flags, mass, dx, dy, expected) in [
            (0, 1, 0, 0, 11),
            (COLLISION, 1, 0, 0, 11),
            (NONSOLID, 1, 0, 0, 30),
            (DISAPPEARING, 1, 0, 0, 30),
            (0, 100, 0, 0, 11),
            (0, 101, 0, 0, 30),
            (0, 1, 180 * 4, 0, 29),
            (0, 1, -(180 * 4 + 3), 0, 29),
            (0, 1, 181 * 4, 0, 30),
            (0, 1, 127 * 4, -127 * 4, 29),
            (0, 1, 128 * 4, 128 * 4, 30),
        ] {
            objects.push((object(&_battle, flags as u16, mass, 30, dx, dy), expected));
        }
        let marine_owner = object(&_battle, (NONSOLID | DISAPPEARING) as u16, 1, 1, 0, "");
        let marine = marine_owner.id;
        battle::get_mut(marine).state.pre = Some(uqm_engine::battle::ElementHook::new(
            "ships::races::shofixti_native::intruder_preprocess",
            intruder_preprocess,
        ));
        battle::get_mut(marine).state.collide = Some(uqm_engine::battle::CollisionHook::new(
            "ships::races::shofixti_native::marine_collision",
            marine_collision,
        ));
        let preprocess_only_owner = object(&_battle, NONSOLID as u16, 1, 1, 0, "");
        let preprocess_only = preprocess_only_owner.id;
        battle::get_mut(preprocess_only).state.pre = Some(uqm_engine::battle::ElementHook::new(
            "ships::races::shofixti_native::intruder_preprocess",
            intruder_preprocess,
        ));
        let collision_only_owner = object(&_battle, NONSOLID as u16, 1, 1, 0, "");
        let collision_only = collision_only_owner.id;
        battle::get_mut(collision_only).state.collide =
            Some(uqm_engine::battle::CollisionHook::new(
                "ships::races::shofixti_native::marine_collision",
                marine_collision,
            ));
        let fragile_owner = object(&_battle, 0, 1, 19, 0, "");
        let fragile = fragile_owner.id;
        let kill = ship.arm().unwrap();
        let deferred = battle::tail().unwrap();
        assert_eq!(
            battle::get(enemy.id).state.hits,
            50,
            "damage must be deferred"
        );
        with_rng(2, 0, || hooks::invoke_element(kill, deferred));
        assert_eq!(battle::get(enemy.id).state.hits, 31);
        assert_eq!(enemy.inner.descriptor_mut().stats.ship_info.crew_level, 31);
        for (object, hp) in &mut objects {
            let obj = object.id;
            assert_eq!(battle::get(obj).state.hits, *hp);
            assert_eq!(battle::get(obj).state.life, 50);
        }
        for obj in [marine, fragile] {
            assert_eq!(battle::get(obj).state.hits, "");
            assert_eq!(battle::get(obj).state.life, "");
        }
        for obj in [preprocess_only, collision_only] {
            assert_eq!(battle::get(obj).state.hits, 1);
        }
        enemy.inner.descriptor_mut().stats.ship_info.crew_level = 1;
        battle::get_mut(enemy.id).state.hits = 1;
        hooks::invoke_element(kill, deferred);
        assert_eq!(battle::get(enemy.id).state.life, "");
        assert_eq!(enemy.inner.descriptor_mut().stats.ship_info.crew_level, "");
    })
}

#[test]
fn failed_deferred_allocation_still_kills_the_ship() {
    battle_context::run(|_| {
        let _battle = Battle::new(1);
        let mut ship = Ship::new(&_battle, "");
        assert!(with_rng(4, 0, || ship.arm()).is_none());
        assert_eq!({ battle::tail() }, Some(ship.id));
        assert_eq!(battle::get(ship.id).state.life, "");
        assert_eq!(battle::get(ship.id).state.hits, "");
        assert_eq!(ship.inner.descriptor_mut().stats.ship_info.crew_level, "");
        assert!(battle::get(ship.id).state.death.is_some());
    })
}

#[test]
fn glory_death_selects_the_winner_preserves_prior_winners_and_counts_the_death() {
    battle_context::run(|_| {
        for (other_crew, other_mass, prior, expected_self, ditty) in [
            (6, 1, 0, false, true),
            (0, 1, 0, true, true),
            (0, 11, 0, false, true),
            (6, 12, 0, true, true),
            (6, 1, 1, true, false),
            (6, 1, 2, false, true),
        ] {
            let _battle = Battle::new(8);
            let mut ship = Ship::new(&_battle, "");
            let mut other = Ship::new(&_battle, 1);
            other.inner.descriptor_mut().stats.ship_info.crew_level = other_crew;
            battle::get_mut(other.id).state.mass = other_mass;
            if prior == 1 {
                crate::battle_context::with(|cx| {
                    uqm_modes::battle::tactrans_native::set_winner_ship(
                        cx,
                        Some(ship.inner.ship_id),
                    )
                });
            }
            if prior == 2 {
                crate::battle_context::with(|cx| {
                    uqm_modes::battle::tactrans_native::set_winner_ship(
                        cx,
                        Some(other.inner.ship_id),
                    )
                });
            }
            ship.arm();
            let death = battle::get(ship.id).state.death.unwrap();
            with_rng(13, 0, || hooks::invoke_element(death, ship.id));
            assert_eq!(
                crate::battle_context::with(|cx| cx.winner()),
                Some(if expected_self {
                    ship.inner.ship_id
                } else {
                    other.inner.ship_id
                })
            );
            let expected_status = if expected_self {
                ship.inner.ship_mut().state.status
            } else {
                other.inner.ship_mut().state.status
            };
            assert_eq!(expected_status & 0x200 != 0, ditty);
            assert_eq!(crate::battle_context::with(|cx| cx.b.counters[0]), 9);
            assert_eq!(battle::get(ship.id).state.life, 36);
            assert_eq!(ship.inner.descriptor_mut().stats.ship_info.energy_level, "");
            assert_eq!(battle::get(ship.id).state.velocity.travel_angle, "");
            assert!(
                battle::get(ship.id).state.pre.is_some()
                    && battle::get(ship.id).state.post.is_some()
                    && battle::get(ship.id).state.death.is_some()
            );
        }
    })
}

#[test]
fn glory_flash_switch_and_explosion_color_sequence_use_twelve_frame_ship_death() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        let mut ship = Ship::new(&_battle, "");
        ship.arm();
        hooks::invoke_element(battle::get(ship.id).state.death.unwrap(), ship.id);
        let flash = battle::get(ship.id).state.pre.unwrap();
        for (life, color) in [
            (36, (255, 255, 255, 255)),
            (35, (255, 255, 82, 255)),
            (34, (255, 255, 255, 255)),
        ] {
            battle::get_mut(ship.id).state.life = life;
            with_rng(3, 0, || hooks::invoke_element(flash, ship.id));
            assert_eq!(battle::prim(ship.id).kind, STAMPFILL_PRIMITIVE);
            assert_eq!(rgba(battle::prim(ship.id).color), color);
            assert_ne!(battle::get(ship.id).state.flags & CHANGING as u16, "");
        }
        battle::get_mut(ship.id).state.life = 33;
        with_rng(3, 0, || hooks::invoke_element(flash, ship.id));
        assert!(battle::get(ship.id).state.pre.is_none());
        assert_eq!(battle::prim(ship.id).kind, EMPTY_PRIMITIVE);
        let explosion = battle::tail().unwrap();
        assert_ne!(explosion, ship.id);
        assert_eq!(
            battle::get(explosion).state.flags,
            (APPEARING | FINITE_LIFE | NONSOLID) as u16
        );
        assert_eq!(battle::get(explosion).state.player, -1);
        assert_eq!(battle::get(explosion).state.life, 10);
        assert_eq!(battle::get(explosion).state.hits, "");
        assert_eq!(battle::get(explosion).state.mass, "");
        assert_eq!(battle::get(explosion).parent, battle::get(ship.id).parent);
        assert_eq!(
            battle::get(explosion).state.current.image.frame.raw(),
            ship.special_frames.frame(0)
        );
        assert_eq!(
            battle::get(explosion).state.current.image.frames,
            ship.inner.frame_set(2)
        );
        assert_eq!(
            (
                battle::get(explosion).state.current.location.x,
                battle::get(explosion).state.current.location.y
            ),
            (4000, 4000)
        );
        assert_eq!(battle::prim(explosion).kind, STAMPFILL_PRIMITIVE);
        assert_eq!(rgba(battle::prim(explosion).color), (255, 255, 255, 255));
        assert!(
            battle::get(explosion).state.post.is_none()
                && battle::get(explosion).state.death.is_none()
        );
        let animate = battle::get(explosion).state.pre.unwrap();
        for color in [
            (255, 255, 82, 255),
            (255, 82, 82, 255),
            (165, 82, 0, 255),
            (165, 0, 0, 255),
            (165, 0, 0, 255),
        ] {
            battle::get_mut(explosion).state.next.image.frame = ship.special_frames.selection(7);
            with_rng(3, 0, || hooks::invoke_element(animate, explosion));
            assert_eq!(
                (battle::get(explosion).state.next.image.frame.raw()).index(),
                1,
                "advance current, not next frame"
            );
            assert_eq!(rgba(battle::prim(explosion).color), color);
        }
        battle::prim_mut(explosion).color = Color {
            r: 255,
            g: 255,
            b: 255,
            a: 0,
        };
        hooks::invoke_element(animate, explosion);
        assert_eq!(
            rgba(battle::prim(explosion).color),
            (255, 255, 255, ""),
            "sameColor includes alpha"
        );
    })
}

#[test]
fn failed_visual_explosion_allocation_still_hides_the_ship() {
    battle_context::run(|_| {
        let _battle = Battle::new(1);
        let mut ship = Ship::new(&_battle, "");
        ship.arm();
        hooks::invoke_element(battle::get(ship.id).state.death.unwrap(), ship.id);
        battle::get_mut(ship.id).state.life = 33;
        hooks::invoke_element(battle::get(ship.id).state.pre.unwrap(), ship.id);
        assert_eq!({ battle::tail() }, Some(ship.id));
        assert_eq!(battle::prim(ship.id).kind, EMPTY_PRIMITIVE);
        assert!(battle::get(ship.id).state.pre.is_none());
    })
}

fn sample_weapon(input: &uqm_engine::input::InputSession, side: usize, pressed: bool) {
    input.set_player_key(side, KEY_WEAPON as usize, pressed);
    let sampled = input.immediate();
    input.advance(
        sampled,
        sampled,
        uqm_rust::time::counter_abi::get_time_counter(),
    );
}

#[test]
fn glory_mutual_loss_applies_both_rosters_and_selects_both_replacements() {
    battle_context::run(|input| {
        let renderer = crate::battle_context::renderer();
        use uqm_modes::battle::tactrans_native as transitions;
        use uqm_modes::pickship::ffi::get_encounter_star_ship_with_picker;
        let fixture_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp");
        std::fs::create_dir_all(&fixture_root).unwrap();
        let directory = tempfile::tempdir_in(fixture_root).unwrap();
        std::fs::create_dir(directory.path().join("font")).unwrap();
        std::fs::write(directory.path().join("font/not-a-glyph.txt"), []).unwrap();
        {
            use uqm_engine::graphics::drawable::LoadedDrawable;
            let content =
                uqm_engine::test_support::native_session::ContentMount::new(directory.path());
            let font = uqm_engine::graphics::font::LoadedFont::load_file(
                &renderer,
                content.content_directory(),
                c"font",
            )
            .unwrap_or_else(|error| panic!("font fixture: {error}"));
            let catalog =
                uqm_engine::resource::CatalogBuilder::new(content.content_directory().clone())
                    .finish();
            crate::battle_context::with(|cx| cx.kernel.admit_content(catalog));
            drop(content);
            let context = uqm_engine::graphics::context::LoadedContext::create(
                &renderer,
                c"melee-death-test",
            );
            let screens = uqm_engine::test_support::native_probe::DrawQueue::init(&renderer);
            let picker = LoadedDrawable::create(&renderer, 2, 149, 55, 2).unwrap();
            let status = LoadedDrawable::create(&renderer, 2, 1, 1, 4).unwrap();
            let saved_graphics = crate::battle_context::with(|cx| {
                let saved = (
                    cx.kernel.off_screen_context,
                    cx.kernel.tiny_font,
                    cx.kernel.status_frame,
                );
                cx.kernel.off_screen_context = Some(context.context());
                cx.kernel.tiny_font = Some(font.font());
                cx.kernel.status_frame = status.first_frame();
                saved
            });
            for computer in [false, true] {
                for initial in [[2, 2], [1, 2], [2, 1], [1, 1]] {
                    let _battle = Battle::new(16);
                    let saved_controls = input.player_controls();
                    crate::battle_context::with(|cx| {
                        cx.b.selection_frames = Some(std::array::from_fn(|player| {
                            picker.lease().context_frame(player)
                        }));
                    });
                    crate::battle_context::with(|cx| {
                        cx.world.set_activity(SUPER_MELEE | IN_BATTLE)
                    });
                    crate::battle_context::with(|cx| cx.b.counters = initial);
                    let mut ship = Ship::new(&_battle, "");
                    let mut other = Ship::new(&_battle, 1);
                    ship.inner.ship_mut().species_id = SPECIES_ID_SHOFIXTI_ID;
                    other.inner.ship_mut().species_id = SPECIES_ID_SHOFIXTI_ID;
                    let mut reserves = [PoolShip::new(0), PoolShip::new(1)];
                    let inputs = std::array::from_fn::<_, 2, _>(|side| {
                        uqm_engine::battle::input::InputContext::new(
                            side as u16,
                            if computer && side == 1 { 2 } else { 1 },
                        )
                    });
                    let saved_inputs = crate::battle_context::with(|cx| {
                        std::array::from_fn::<_, 2, _>(|side| {
                            cx.kernel
                                .replace_player_input(side, Some(inputs[side].clone()))
                        })
                    });
                    for side in 0..2 {
                        let active = if side == 0 {
                            ship.inner.ship_id
                        } else {
                            other.inner.ship_id
                        };
                        reserves[side].record().species_id = SPECIES_ID_SHOFIXTI_ID;
                        reserves[side].record().index = 1;
                        reserves[side].record().state.player = side as i16;
                        crate::battle_context::with(|cx| {
                            let mut ships = cx.kernel.ships(side);
                            let active = ships.link(active);
                            ships.put(active);
                            if initial[side] > 1 {
                                let reserve = ships.link(reserves[side].ship_id);
                                ships.put(reserve);
                            }
                        });
                    }
                    // Arm the real glory device, execute its area damage, then
                    // process both deaths within the same simulated frame.
                    let blast = ship.arm().unwrap();
                    hooks::invoke_element(blast, battle::tail().unwrap());
                    let own = ship.inner.descriptor_mut().stats.ship_info.crew_level;
                    let rival = other.inner.descriptor_mut().stats.ship_info.crew_level;
                    assert_eq!((own, rival), (0, ""));
                    hooks::invoke_element(battle::get(ship.id).state.death.unwrap(), ship.id);
                    core(transitions::ship_death, other.id);
                    let remaining = crate::battle_context::with(|cx| cx.b.counters);
                    assert_eq!(remaining, [initial[0] - 1, initial[1] - 1]);
                    let own = ship.inner.ship_mut().species_id;
                    let rival = other.inner.ship_mut().species_id;
                    assert_eq!((own, rival), (SPECIES_ID_NO_ID, SPECIES_ID_NO_ID));
                    core(transitions::cleanup_dead_ship, ship.id);
                    core(transitions::cleanup_dead_ship, other.id);
                    crate::battle_context::with(|cx| transitions::stop_ditty(cx.kernel));
                    let expected_selection = initial == [2, 2];
                    let mut selected = [false; 2];
                    for side in 0..2 {
                        let outgoing = if side == 0 { ship.id } else { other.id };
                        // The fixture owns its frame buffers, rather than the
                        // resource loader used by production free_ship.
                        let mut desc = if side == 0 {
                            ship.inner.descriptor_mut()
                        } else {
                            other.inner.descriptor_mut()
                        };
                        desc.ship_data.ship = uqm_engine::battle::frames::FrameArray::EMPTY;
                        desc.ship_data.weapon = uqm_engine::battle::frames::FrameArray::EMPTY;
                        desc.ship_data.special = uqm_engine::battle::frames::FrameArray::EMPTY;
                        drop(desc);
                        crate::battle_context::with(|cx| {
                            transitions::new_ship_with_picker(cx, outgoing, |cx, last, player| {
                                let activity = cx.world.activity_control();
                                let runtime = cx.kernel_mut().input_runtime();
                                {
                                    assert_eq!(player as usize, side);
                                    let chosen = get_encounter_star_ship_with_picker(
                                        cx,
                                        runtime.input(),
                                        activity,
                                        Some(last),
                                        player,
                                        |cx, player| {
                                            selected[side] = true;
                                            let mut state = FleetSelection::default();
                                            let p = &mut state.player[player as usize];
                                            p.selecting = true;
                                            p.col = 1;
                                            // Expire the computer's display delay without a sleep.
                                            p.entered_at = u32::MAX - 419;
                                            if !(computer && side == 1) {
                                                runtime
                                                    .input()
                                                    .set_player_control(side, side as u32);
                                                sample_weapon(runtime.input(), side, true);
                                            }
                                            let result = {
                                                let mut observer = uqm_engine::observe::Unobserved;
                                                let mut io = uqm_engine::observe::Io {
                                                    observer: &mut observer,
                                                };
                                                uqm_modes::supermelee::native::battle_picker::live::select_ship(cx, &mut io, runtime.input(), &inputs[side], &mut state)
                                            };
                                            sample_weapon(runtime.input(), side, false);
                                            assert_eq!(result, 1);
                                            assert!(state.player[side].done);
                                            assert_eq!(
                                                state.player[side].ship,
                                                Some(reserves[side].ship_id)
                                            );
                                            state.player[side].ship
                                        },
                                    );
                                    assert_eq!(chosen.is_some(), expected_selection);
                                    chosen.is_some()
                                }
                            })
                        });
                    }
                    assert_eq!(selected, [expected_selection; 2]);
                    let remaining = crate::battle_context::with(|cx| cx.b.counters);
                    assert_eq!(remaining, [initial[0] - 1, initial[1] - 1]);
                    assert_eq!(
                        crate::battle_context::with(|cx| cx.world.activity()) & CHECK_ABORT,
                        0
                    );
                    assert_eq!(
                        crate::battle_context::with(|cx| cx.world.activity()) & IN_BATTLE != 0,
                        expected_selection
                    );
                    crate::battle_context::with(|cx| {
                        for (side, input) in saved_inputs.into_iter().enumerate() {
                            cx.kernel.replace_player_input(side, input);
                        }
                    });
                    crate::battle_context::with(|cx| cx.b.selection_frames = None);
                    for (side, template) in saved_controls.into_iter().enumerate() {
                        input.set_player_control(side, template);
                    }
                }
            }
            crate::battle_context::with(|cx| {
                (
                    cx.kernel.off_screen_context,
                    cx.kernel.tiny_font,
                    cx.kernel.status_frame,
                ) = saved_graphics;
            });
            drop((font, context, picker, status, screens));
        }
    })
}

#[path = "support/hooks.rs"]
mod hooks;
