//! Live Thraddash callbacks, using the engine queue, frames, velocity and RNG.
#![forbid(unsafe_code)]

#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;
#[path = "support/special_hooks.rs"]
mod special_hooks;
use crate::battle_context::random;
use crate::battle_context::seed_random;
use battle::{Battle, FrameSet, PoolElement, PoolShip, Ship};
use uqm_content::ships::native::{cosine, facing_to_angle, sine};
use uqm_engine::battle::ai_constants::ENEMY_WEAPON_INDEX;
use uqm_engine::battle::ai_constants::FIRES_FORE;
use uqm_engine::battle::ai_constants::IGNORE_SIMILAR;
use uqm_engine::battle::ai_constants::LEFT;
use uqm_engine::battle::ai_constants::MOVEMENT_STATE_ENTICE;
use uqm_engine::battle::ai_constants::MOVEMENT_STATE_NO_MOVEMENT;
use uqm_engine::battle::ai_constants::MOVEMENT_STATE_PURSUE;
use uqm_engine::battle::ai_constants::RIGHT;
use uqm_engine::battle::ai_constants::SPECIAL;
use uqm_engine::battle::ai_constants::THRUST;
use uqm_engine::battle::ai_constants::WEAPON;
use uqm_engine::battle::flags::APPEARING;
use uqm_engine::battle::flags::CHANGING;
use uqm_engine::battle::flags::COLLISION;
use uqm_engine::battle::flags::CREW_OBJECT;
use uqm_engine::battle::flags::DISAPPEARING;
use uqm_engine::battle::flags::FINITE_LIFE;
use uqm_engine::battle::flags::MAX_TIME_VALUE;
use uqm_engine::battle::flags::NONSOLID;
use uqm_engine::battle::flags::NORMAL_LIFE;
use uqm_engine::battle::flags::PLAYER_SHIP;
use uqm_engine::battle::flags::PRE_PROCESS;
use uqm_engine::battle::flags::SHIP_AT_MAX_SPEED;
use uqm_engine::battle::flags::SHIP_BEYOND_MAX_SPEED;
use uqm_engine::battle::flags::SHIP_IN_GRAVITY_WELL;
use uqm_engine::battle::motion::inertial_thrust;
use uqm_engine::battle::Concern;
use uqm_engine::battle::ElementId;
use uqm_engine::battle::EMPTY_PRIMITIVE;
use uqm_engine::battle::STAMP_PRIMITIVE;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::velocity::VelocityDesc;
use uqm_engine::math::velocity::VELOCITY_SHIFT;
use uqm_engine::species::species_id::SPECIES_ID_THRADDASH_ID;
use uqm_engine::test_support::native_probe::{graphics_status, set_graphics_status};

fn burn(ship: &mut Ship<'_>) -> ElementId {
    ship.ship_mut().state.status |= SPECIAL as u16;
    let head = battle::head();
    ship.preprocess();
    let trail = battle::head().unwrap_or_else(|| panic!("queued trail"));
    assert_ne!(Some(trail), head);
    trail
}
fn fire(ship: &mut Ship<'_>) -> Option<ElementId> {
    ship.weapon_handles(1)[0]
}
fn queued() -> Vec<ElementId> {
    let mut result = Vec::new();
    let mut cursor = battle::head();
    while let Some(h) = cursor {
        result.push(h);
        assert!(result.len() <= 64, "display queue cycle");
        cursor = battle::succ(h);
    }
    result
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

fn velocity(e: ElementId) -> (i16, i16) {
    let (velocity_x, velocity_y) = (battle::get(e).state.velocity).get_current_components();
    let (x, y) = (velocity_x as i16, velocity_y as i16);
    (x, y)
}

fn with_rng<T>(seed: u32, used: usize, action: impl FnOnce() -> T) -> T {
    seed_random(seed);
    for _ in 0..used {
        random();
    }
    let expected = random();
    seed_random(seed);
    let result = action();
    assert_eq!(random(), expected, "RNG consumption: {used}");
    result
}

fn concerns() -> [Concern; 4] {
    [Concern {
        object: None,
        facing: 0,
        which_turn: 0,
        movement: MOVEMENT_STATE_NO_MOVEMENT,
    }; 4]
}

fn think(ship: &mut Ship, c: &mut [Concern; 4], input: u8, count: u16) -> u8 {
    ship.ship_mut().state.input = input;
    ship.think(ship.id, c, count);
    ship.ship_mut().state.input
}

#[test]
fn descriptor_matches_all_c_initializer_fields_and_resources() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let d = battle::descriptor(SPECIES_ID_THRADDASH_ID);
            assert_eq!(d.stats.ship_info.ship_flags, FIRES_FORE as u16);
            assert_eq!(d.stats.ship_info.ship_cost, 10);
            assert_eq!(
                (d.stats.ship_info.crew_level, d.stats.ship_info.max_crew),
                (8, 8)
            );
            assert_eq!(
                (d.stats.ship_info.energy_level, d.stats.ship_info.max_energy),
                (24, 24)
            );
            assert_eq!(d.resources.strings.unwrap(), c"ship.thraddash.text");
            assert_eq!(d.resources.icons.unwrap(), c"ship.thraddash.icons");
            assert_eq!(
                d.resources.melee_icon.unwrap(),
                c"ship.thraddash.meleeicons"
            );
            assert!(
                d.stats.ship_info.race_strings.is_none()
                    && d.stats.ship_info.icons.is_null()
                    && d.stats.ship_info.melee_icon.is_null()
            );
            assert_eq!(d.fleet.strength, 150);
            assert_eq!((d.fleet.known_loc.x, d.fleet.known_loc.y), (2535, 8358));
            let c = d.stats.characteristics;
            assert_eq!(
                (c.max_thrust, c.thrust_increment, c.energy_regeneration),
                (28, 7, 1)
            );
            assert_eq!(
                (c.weapon_energy_cost, c.special_energy_cost, c.energy_wait),
                (2, 1, 6)
            );
            assert_eq!(
                (
                    c.turn_wait,
                    c.thrust_wait,
                    c.weapon_wait,
                    c.special_wait,
                    c.ship_mass
                ),
                (1, 0, 12, 0, 7)
            );
            for (i, size) in ["large", "medium", "small"].iter().enumerate() {
                for (rsc, name) in [
                    (d.resources.ship[i], "torch"),
                    (d.resources.weapon[i], "horn"),
                    (d.resources.special[i], "napalm"),
                ] {
                    assert_eq!(
                        rsc.unwrap().to_str().unwrap(),
                        format!("ship.thraddash.graphics.{name}.{size}")
                    );
                }
                assert!(
                    d.ship_data.ship.view(i).is_absent()
                        && d.ship_data.weapon.view(i).is_absent()
                        && d.ship_data.special.view(i).is_absent()
                );
            }
            let captain = &d.ship_data.captain_control;
            assert_eq!(
                d.resources.captain.unwrap(),
                c"ship.thraddash.graphics.captain"
            );
            assert!(
                captain.background.is_null()
                    && captain.turn.is_null()
                    && captain.thrust.is_null()
                    && captain.weapon.is_null()
                    && captain.special.is_absent()
            );
            assert_eq!(d.resources.victory.unwrap(), c"ship.thraddash.ditty");
            assert_eq!(d.resources.sounds.unwrap(), c"ship.thraddash.sounds");
            assert!(d.ship_data.victory_ditty.is_null() && d.ship_data.ship_sounds.is_none());
            assert_eq!(
                (
                    d.stats.intelligence.maneuverability,
                    d.stats.intelligence.weapon_range
                ),
                (0, 900)
            );
            assert!(d.callbacks()[1] != 0 && d.callbacks()[3] != 0 && d.callbacks()[4] != 0);
            assert!(d.callbacks()[2] == 0 && d.callbacks()[0] == 0);
            let mut owned = battle::descriptor(SPECIES_ID_THRADDASH_ID);
            owned.stats.ship_info.energy_level = 17;
            owned.race_callbacks.pre = uqm_engine::battle::Selection::Disabled;
            let fresh = battle::descriptor(SPECIES_ID_THRADDASH_ID);
            assert_eq!(fresh.callbacks(), d.callbacks());
            assert_eq!(fresh.stats.ship_info.energy_level, 24);
            assert_eq!(owned.stats.ship_info.energy_level, 17);
            assert_eq!(owned.callbacks()[1], 0);
        }
    })
}

#[test]
fn horn_uses_next_location_exact_facing_speed_and_offsets_without_inheriting_velocity() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            (battle::get_mut(ship.id).state.velocity).set_components(1000, -1000);
            battle::get_mut(ship.id).state.next.location = Point {
                x: i16::MAX - 5,
                y: i16::MIN + 5,
            };
            for facing in 0..16 {
                ship.ship_mut().state.facing = facing;
                let h = with_rng(101, 0, || fire(&mut ship)).unwrap();
                let e = h;
                let angle = facing_to_angle(i32::from(facing));
                let vx = cosine(angle, 120 << VELOCITY_SHIFT);
                let vy = sine(angle, 120 << VELOCITY_SHIFT);
                assert_eq!(velocity(e), (vx, vy));
                assert_eq!(
                    battle::get(e).state.current.location.x,
                    (i32::from(i16::MAX) - 5 + i32::from(cosine(angle, 36))
                        - (i32::from(vx) >> VELOCITY_SHIFT)) as i16
                );
                assert_eq!(
                    battle::get(e).state.current.location.y,
                    (i32::from(i16::MIN) + 5 + i32::from(sine(angle, 36))
                        - (i32::from(vy) >> VELOCITY_SHIFT)) as i16
                );
                assert_eq!(
                    battle::get(e).state.current.image.frame.raw(),
                    ship.raw_frame(1, facing as usize)
                );
                assert_eq!(battle::get(e).state.current.image.frames, ship.frame_set(1));
                assert_eq!(
                    battle::get(e).state.flags,
                    (APPEARING | FINITE_LIFE | IGNORE_SIMILAR) as u16
                );
                assert_eq!(battle::get(e).state.life, 15);
                assert_eq!(battle::get(e).state.hits, 2);
                assert_eq!(battle::get(e).state.mass, 1);
                assert_eq!(battle::get(e).state.thrust, 3);
                assert_eq!(battle::get(e).state.player, 1);
                assert!(
                    battle::get(e).state.pre.is_none()
                        && battle::get(e).state.post.is_none()
                        && battle::get(e).state.death.is_none()
                );
                assert!(battle::get(e).state.collide.is_some());
                assert!(battle::get(e).parent == uqm_engine::battle::Parent::None);
                assert_eq!(battle::prim(e).kind, STAMP_PRIMITIVE);
                assert_eq!(queued(), vec![ship.id]);
                battle_context::dispose(h);
            }
        }
    })
}

#[test]
fn failed_horn_and_napalm_allocation_keep_the_c_return_and_energy_semantics() {
    battle_context::run(|_| {
        let _battle = Battle::new(1);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            assert!(with_rng(2, 0, || fire(&mut ship)).is_none());
            ship.ship_mut().state.status = SPECIAL as u16;
            with_rng(2, 0, || ship.preprocess());
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 23);
            assert_eq!(ship.ship_mut().state.energy_counter, 6);
            assert_eq!(velocity(ship.id), (0, -12 * 32));
            assert_eq!(battle::get(ship.id).state.thrust, 1);
            assert_eq!(queued(), vec![ship.id]);
            {
                let descriptor = ship.descriptor_mut();
                assert_eq!(
                    (
                        descriptor.stats.characteristics.max_thrust,
                        descriptor.stats.characteristics.thrust_increment
                    ),
                    (28, 7)
                );
            }
        }
    })
}

#[test]
fn afterburner_inserts_owned_invisible_napalm_at_the_head_in_newest_first_order() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            ship.ship_mut().state.facing = 7;
            battle::get_mut(ship.id).state.next.location = Point { x: -9, y: 13 };
            battle_context::observe();
            battle_context::events();
            let first = with_rng(31, 0, || burn(&mut ship));
            assert_eq!(
                special_hooks::count(&battle_context::events(), "thraddash"),
                1
            );
            assert_eq!(queued(), vec![first, ship.id]);
            let second = with_rng(31, 0, || burn(&mut ship));
            assert_eq!(
                special_hooks::count(&battle_context::events(), "thraddash"),
                1
            );
            assert_eq!(queued(), vec![second, first, ship.id]);
            for e in [first, second] {
                assert_eq!(
                    battle::get(e).parent,
                    uqm_engine::battle::Parent::Ship(ship.ship_id)
                );
                assert!(battle::get(e).target.is_none());
                assert_eq!(
                    battle::get(e).state.flags,
                    (APPEARING | FINITE_LIFE | IGNORE_SIMILAR | NONSOLID | PRE_PROCESS) as u16
                );
                assert_eq!(battle::get(e).state.life, 48);
                assert_eq!(battle::get(e).state.hits, 1);
                assert_eq!(battle::get(e).state.mass, 2);
                assert_eq!(battle::get(e).state.turn, 5);
                assert_eq!(battle::get(e).state.thrust, 0);
                assert_eq!(battle::get(e).state.player, 1);
                assert_eq!(
                    battle::get(e).state.current.image.frame.raw(),
                    ship.raw_frame(2, 9)
                );
                assert_eq!(
                    battle::get(e).state.next.image.frame.raw(),
                    battle::get(e).state.current.image.frame.raw()
                );
                assert_eq!(
                    battle::get(e).state.next.image.frames,
                    battle::get(e).state.current.image.frames
                );
                assert_eq!(
                    (
                        battle::get(e).state.current.location.x,
                        battle::get(e).state.current.location.y
                    ),
                    (-9, 13)
                );
                assert_eq!(
                    (
                        battle::get(e).state.next.location.x,
                        battle::get(e).state.next.location.y
                    ),
                    (-9, 13)
                );
                assert_eq!(velocity_fields(&battle::get(e).state.velocity), [0; 9]);
                assert_eq!(battle::prim(e).kind, EMPTY_PRIMITIVE);
                assert!(
                    battle::get(e).state.pre.is_some() && battle::get(e).state.collide.is_some()
                );
            }
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 22);
        }
    })
}

#[test]
fn boost_uses_temporary_characteristics_and_preserves_the_inertial_thrust_result() {
    battle_context::run(|_| {
        let _battle = Battle::new(64);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            for (speed, face, old, status, wait) in [
                (0, 0, 0, 0, 0),
                (28, 0, 0, SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED, 0),
                (72, 0, SPECIAL, SHIP_AT_MAX_SPEED, 3),
                (
                    80,
                    4,
                    SPECIAL,
                    SHIP_AT_MAX_SPEED | SHIP_IN_GRAVITY_WELL,
                    255,
                ),
            ] {
                ship.ship_mut().state.facing = face;
                uqm_modes::battle::velocity::set_velocity_vector(
                    &mut battle::get_mut(ship.id).state.velocity,
                    speed,
                    0,
                );
                ship.ship_mut().state.old_status = old as u16;
                ship.ship_mut().state.status = (SPECIAL | THRUST | status) as u16;
                battle::get_mut(ship.id).state.thrust = wait;
                let mut expected_desc = battle::descriptor(SPECIES_ID_THRADDASH_ID);
                expected_desc.stats.characteristics = ship.descriptor_mut().stats.characteristics;
                expected_desc.stats.ship_info = ship.descriptor_mut().stats.ship_info;
                expected_desc.stats.characteristics.max_thrust = 72;
                expected_desc.stats.characteristics.thrust_increment = 12;
                let mut expected_ss = PoolShip::new(0);
                let value = ship.ship_mut().species_id;
                expected_ss.record().species_id = value;
                let value = ship.ship_mut().ship_element;
                expected_ss.record().ship_element = value;
                crate::battle_context::with(|cx| {
                    let state = cx.ship_state(ship.ship_id);
                    *cx.ship_state_mut(expected_ss.ship_id) = state;
                });
                expected_ss.record().descriptor = Some(Box::new(expected_desc));
                if old == 0 {
                    expected_ss.record().state.status &=
                        !((SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16);
                }
                let expected = PoolElement::new();
                crate::battle_context::with(|cx| cx.copy_allocated_element(expected.id, ship.id));
                battle::get_mut(expected.id).parent =
                    uqm_engine::battle::Parent::Ship(expected_ss.ship_id);
                let thrust_status =
                    crate::battle_context::with(|cx| inertial_thrust(cx, expected.id));
                with_rng(7, 0, || burn(&mut ship));
                assert_eq!(
                    velocity_fields(&battle::get(ship.id).state.velocity),
                    velocity_fields(&battle::get(expected.id).state.velocity)
                );
                assert_eq!(
                    ship.ship_mut().state.status,
                    (SPECIAL | THRUST) as u16 | thrust_status
                );
                assert_eq!(
                    battle::get(ship.id).state.thrust,
                    if wait == 0 { 1 } else { wait }
                );
                {
                    let descriptor = ship.descriptor_mut();
                    assert_eq!(
                        (
                            descriptor.stats.characteristics.max_thrust,
                            descriptor.stats.characteristics.thrust_increment
                        ),
                        (28, 7)
                    );
                }
            }
        }
    })
}

#[test]
fn repeated_boost_reaches_72_and_release_marks_coasting_beyond_normal_speed() {
    battle_context::run(|_| {
        let _battle = Battle::new(16);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            for frame in 1..=7 {
                with_rng(45, 0, || burn(&mut ship));
                assert_eq!(velocity(ship.id), (0, -32 * (frame.min(6) * 12)));
                assert_eq!(
                    ship.ship_mut().state.status & SHIP_AT_MAX_SPEED as u16 != 0,
                    frame == 7
                );
                {
                    let mut record = ship.ship_mut();
                    record.state.old_status = record.state.status;
                }
            }
            let before = queued();
            ship.ship_mut().state.status &= !(SPECIAL as u16);
            ship.preprocess();
            assert_eq!(
                ship.ship_mut().state.status & (SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16,
                (SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16
            );
            assert_eq!(queued(), before);
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 17);
            assert_eq!(velocity(ship.id), (0, -72 * 32));
        }
    })
}

#[test]
fn no_key_and_exhausted_energy_leave_velocity_and_queue_alone() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            (battle::get_mut(ship.id).state.velocity).set_components(123, -456);
            let v = velocity_fields(&battle::get(ship.id).state.velocity);
            battle_context::observe();
            for (current, old, expected) in [
                (0, SPECIAL, 0),
                (SHIP_AT_MAX_SPEED, 0, SHIP_AT_MAX_SPEED),
                (
                    SHIP_AT_MAX_SPEED,
                    SPECIAL,
                    SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED,
                ),
            ] {
                ship.ship_mut().state.status = current as u16;
                ship.ship_mut().state.old_status = old as u16;
                battle_context::events();
                ship.preprocess();
                assert_eq!(
                    special_hooks::count(&battle_context::events(), "thraddash"),
                    0
                );
                assert_eq!(ship.ship_mut().state.status, expected as u16);
                assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 24);
            }
            ship.descriptor_mut().stats.ship_info.energy_level = 0;
            ship.ship_mut().state.energy_counter = 17;
            ship.ship_mut().state.status = (SPECIAL | SHIP_AT_MAX_SPEED) as u16;
            battle_context::events();
            with_rng(8, 0, || ship.preprocess());
            // Held SPECIAL with no energy to pay for it does not activate the afterburner.
            assert_eq!(
                special_hooks::count(&battle_context::events(), "thraddash"),
                0
            );
            assert_eq!(
                ship.ship_mut().state.status,
                (SPECIAL | SHIP_AT_MAX_SPEED | (1 << 5)) as u16
            );
            assert_eq!(ship.ship_mut().state.energy_counter, 17);
            assert_eq!(battle::get(ship.id).state.thrust, 0);
            assert_eq!(velocity_fields(&battle::get(ship.id).state.velocity), v);
            assert_eq!(queued(), vec![ship.id]);
        }
    })
}

#[test]
fn napalm_materializes_without_decaying_and_initializes_the_intersection_from_next_image() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let e = burn(&mut ship);
            let next_frames = FrameSet::new(10);
            battle::get_mut(e).state.next.image.frames = uqm_engine::battle::frames::Frames::shared(
                uqm_engine::battle::frames::SharedFrames::Fixture(0),
                next_frames.array(),
            );
            battle::get_mut(e).state.next.image.frame = next_frames.selection(7);
            battle::get_mut(e).state.current.location = Point { x: -9, y: 13 };
            battle::get_mut(e).state.next.location = Point { x: 42, y: -5 };
            (battle::get_mut(e).state.velocity).set_components(1001, -4003);
            battle::get_mut(e).state.velocity.error.width = 19;
            let callback = battle::get(e)
                .state
                .pre
                .unwrap_or_else(|| panic!("installed napalm callback"));
            with_rng(66, 0, || hooks::invoke_element(callback, e));
            assert_eq!(velocity_fields(&battle::get(e).state.velocity), [0; 9]);
            assert_eq!(battle::get(e).state.flags & NONSOLID as u16, 0);
            assert_ne!(battle::get(e).state.flags & APPEARING as u16, 0);
            assert_eq!(battle::get(e).state.flags & CHANGING as u16, 0);
            assert_eq!(battle::prim(e).kind, STAMP_PRIMITIVE);
            let i = battle::get(e).intersect_control;
            assert_eq!(
                (i.intersect_stamp.origin.x, i.intersect_stamp.origin.y),
                (-3, 3)
            );
            assert_eq!((i.end_point.x, i.end_point.y), (10, -2));
            assert_eq!(i.intersect_stamp.frame, next_frames.frame(7));
            assert_eq!(battle::get(e).state.turn, 5);
            assert_eq!(
                battle::get(e).state.current.image.frame.raw(),
                ship.raw_frame(2, 9)
            );
            assert_eq!(
                battle::get(e).state.next.image.frame.raw(),
                next_frames.frame(7)
            );
        }
    })
}

#[test]
fn napalm_decay_wait_and_loop_boundary_match_c_including_last_frame_wrap() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let e = burn(&mut ship);
            let callback = battle::get(e)
                .state
                .pre
                .unwrap_or_else(|| panic!("installed napalm callback"));
            hooks::invoke_element(callback, e);
            battle::get_mut(e).state.flags &= !(APPEARING as u16);
            for wait in (0..5).rev() {
                (battle::get_mut(e).state.velocity).set_components(77, 99);
                with_rng(3, 0, || hooks::invoke_element(callback, e));
                assert_eq!(battle::get(e).state.turn, wait);
                assert_eq!(
                    battle::get(e).state.next.image.frame.raw(),
                    ship.raw_frame(2, 9)
                );
                assert_eq!(battle::get(e).state.flags & CHANGING as u16, 0);
                assert_eq!(velocity_fields(&battle::get(e).state.velocity), [0; 9]);
            }
            for (frame, life, expected) in [
                (9, 48, 8),
                (7, 37, 6),
                (6, 37, 9),
                (6, 36, 5),
                (6, 0, 5),
                (0, 1, 9),
            ] {
                battle::get_mut(e).state.current.image.frame = ship.frame(2, frame);
                battle::get_mut(e).state.next.image.frame = ship.frame(2, 2);
                battle::get_mut(e).state.life = life;
                battle::get_mut(e).state.turn = 0;
                battle::get_mut(e).state.flags &= !(CHANGING as u16);
                with_rng(3, 0, || hooks::invoke_element(callback, e));
                assert_eq!(
                    (battle::get(e).state.next.image.frame.raw()).index(),
                    expected
                );
                assert_eq!(battle::get(e).state.turn, 5);
                assert_ne!(battle::get(e).state.flags & CHANGING as u16, 0);
                assert_eq!(battle::get(e).state.life, life);
            }
        }
    })
}

#[test]
fn intelligence_classifies_stationary_threshold_and_turn_limit_without_rng() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let enemy =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            ship.ship_mut().state.special_counter = 1;
            for (x, y, turn, movement) in [
                (0, 0, 8, MOVEMENT_STATE_PURSUE),
                (512, 0, 8, MOVEMENT_STATE_PURSUE),
                (-512, 0, 8, MOVEMENT_STATE_PURSUE),
                (513, 0, 8, MOVEMENT_STATE_ENTICE),
                (512, 1, 8, MOVEMENT_STATE_ENTICE),
                (0, -513, 9, MOVEMENT_STATE_PURSUE),
                (i16::MAX, i16::MIN, 8, MOVEMENT_STATE_ENTICE),
            ] {
                (battle::get_mut(enemy.id).state.velocity)
                    .set_components(i32::from(x), i32::from(y));
                let mut c = concerns();
                c[0].object = Some(enemy.id);
                c[0].which_turn = turn;
                let input = with_rng(4, 0, || {
                    think(&mut ship, &mut c, (SPECIAL | WEAPON) as u8, 0)
                });
                assert_eq!(c[0].movement, movement, "velocity {x},{y}, turn {turn}");
                assert_eq!(
                    input, SPECIAL as u8,
                    "shared pass clears a ready weapon before special-counter exit"
                );
            }
        }
    })
}

#[test]
fn pursuit_boost_requires_three_energy_ready_turn_and_no_active_speed_limit() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let enemy =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            for (energy, wait, input, current, boost) in [
                (2, 0, 0, 0, false),
                (3, 0, 0, 0, true),
                (3, 1, 0, 0, false),
                (3, 0, LEFT, 0, false),
                (3, 0, RIGHT, 0, false),
                (3, 0, 0, SPECIAL | SHIP_AT_MAX_SPEED, false),
                (3, 0, 0, SPECIAL | SHIP_BEYOND_MAX_SPEED, false),
                (3, 0, 0, SPECIAL, true),
                (3, 0, 0, SHIP_AT_MAX_SPEED, true),
            ] {
                ship.descriptor_mut().stats.ship_info.energy_level = energy;
                ship.ship_mut().state.status = current as u16;
                battle::get_mut(ship.id).state.turn = wait;
                let mut c = concerns();
                c[0].object = Some(enemy.id);
                c[0].which_turn = 9;
                let result = with_rng(5, 0, || {
                    think(&mut ship, &mut c, (input | THRUST | SPECIAL) as u8, 0)
                });
                assert_eq!(result & SPECIAL as u8 != 0, boost);
                assert_eq!(result & THRUST as u8 != 0, !boost);
            }
            let mut c = concerns();
            assert_eq!(think(&mut ship, &mut c, SPECIAL as u8, 0), 0);
        }
    })
}

#[test]
fn enticing_weapon_takes_priority_and_uses_rounded_wrapped_travel_angle() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let enemy =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            let weapon =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            battle::get_mut(ship.id).state.turn = 1;
            for facing in 0..16 {
                ship.ship_mut().state.facing = facing;
                for angle in 0..64 {
                    battle::get_mut(weapon.id).state.velocity.travel_angle = angle;
                    let mut c = concerns();
                    c[0].object = Some(enemy.id);
                    c[0].which_turn = 9;
                    c[ENEMY_WEAPON_INDEX as usize].object = Some(weapon.id);
                    c[ENEMY_WEAPON_INDEX as usize].movement = MOVEMENT_STATE_ENTICE;
                    let input = with_rng(73, 0, || think(&mut ship, &mut c, 0, 0));
                    let expected =
                        ((((i32::from(angle) + 32 + 8 + 2) >> 2) - i32::from(facing)) & 15) > 4;
                    assert_eq!(
                        input & SPECIAL as u8 != 0,
                        expected,
                        "facing {facing}, angle {angle}"
                    );
                }
            }
            battle::get_mut(weapon.id).state.velocity.travel_angle = 32;
            ship.ship_mut().state.facing = 0;
            for (energy, wait, input, expected) in [
                (0, 1, THRUST, THRUST | SPECIAL),
                (1, 1, THRUST, SPECIAL),
                (1, 0, 0, SPECIAL),
                (1, 0, LEFT, LEFT),
            ] {
                ship.descriptor_mut().stats.ship_info.energy_level = energy;
                battle::get_mut(ship.id).state.turn = wait;
                let mut c = concerns();
                c[ENEMY_WEAPON_INDEX as usize].object = Some(weapon.id);
                c[ENEMY_WEAPON_INDEX as usize].movement = MOVEMENT_STATE_ENTICE;
                assert_eq!(think(&mut ship, &mut c, input as u8, 0), expected as u8);
            }
        }
    })
}

#[test]
fn entice_ship_geometry_uses_next_locations_and_size_truncation() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let enemy =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            (battle::get_mut(enemy.id).state.velocity).set_components(513, 0);
            for (ship_y, enemy_y, boost) in [
                (4000, 4400, true),
                (4000, 3600, false),
                (i16::MAX - 1, i16::MIN + 1, true),
            ] {
                battle::get_mut(ship.id).state.next.location = Point { x: 4000, y: ship_y };
                battle::get_mut(enemy.id).state.next.location = Point {
                    x: 4000,
                    y: enemy_y,
                };
                let mut c = concerns();
                c[0].object = Some(enemy.id);
                c[0].which_turn = 8;
                let input = with_rng(19, 0, || think(&mut ship, &mut c, THRUST as u8, 0));
                assert_eq!(c[0].movement, MOVEMENT_STATE_ENTICE);
                assert_eq!(input & SPECIAL as u8 != 0, boost);
                assert_eq!(input & THRUST as u8 != 0, !boost);
            }
        }
    })
}

#[test]
fn shared_ai_steers_before_thraddash_decides_whether_to_boost() {
    battle_context::run(|_| {
        let _battle = Battle::new(8);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let enemy =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            battle::get_mut(enemy.id).state.current.location = Point { x: 4400, y: 4000 };
            battle::get_mut(enemy.id).state.next = battle::get(enemy.id).state.current.clone();
            ship.ship_mut().state.weapon_counter = 1;
            let mut c = concerns();
            c[0].object = Some(enemy.id);
            c[0].which_turn = 9;
            let input = with_rng(8, 0, || think(&mut ship, &mut c, 0, 1));
            assert_ne!(input & RIGHT as u8, 0);
            assert_eq!(input & (LEFT | SPECIAL) as u8, 0);
            assert_eq!(
                (battle::get(ship.id).state.next.image.frame.raw()).index(),
                1
            );
        }
    })
}

#[test]
fn owner_cleanup_during_collision_scan_invalidates_the_active_napalm() {
    battle_context::run(|_| {
        let _battle = Battle::new(16);
        {
            let mut ship =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 0, [16, 16, 10], [4, 4]);
            let mut enemy =
                Ship::with_frames(&_battle, SPECIES_ID_THRADDASH_ID, 1, [16, 16, 10], [4, 4]);
            let trail = burn(&mut ship);
            hooks::invoke_element(
                battle::get(trail)
                    .state
                    .pre
                    .unwrap_or_else(|| panic!("installed napalm callback")),
                trail,
            );
            battle::get_mut(trail).state.flags &= !(APPEARING as u16);
            battle::get_mut(trail).state.flags |= PRE_PROCESS as u16;
            battle::get_mut(trail).state.life = 20;
            // Avoid a spawn overlap, so the unfixed traversal reaches its callback.
            battle::get_mut(enemy.id).state.flags |= (PRE_PROCESS | FINITE_LIFE) as u16;
            battle::get_mut(enemy.id).state.collide = Some(
                uqm_engine::battle::CollisionHook::Native(uqm_engine::battle::motion::collision),
            );
            battle::get_mut(enemy.id).state.current.location =
                battle::get(trail).state.current.location;
            battle::get_mut(enemy.id).state.next = battle::get(enemy.id).state.current.clone();
            ship.make_opaque(2);
            enemy.make_opaque(0);
            battle::get_mut(enemy.id).intersect_control = battle::get(trail).intersect_control;
            battle::get_mut(enemy.id)
                .intersect_control
                .intersect_stamp
                .frame = enemy.raw_frame(0, 0);
            battle::get_mut(ship.id).state.life = 0;
            battle::get_mut(ship.id).state.death = Some(uqm_engine::battle::ElementHook::Native(
                uqm_modes::battle::tactrans_native::cleanup_dead_ship,
            ));
            set_graphics_status(graphics_status() | 4);
            let result = crate::battle_context::with(|cx| {
                let next = Some(ship.id);
                let element = trail;
                uqm_modes::battle::process_native::process_collisions(
                    cx,
                    next,
                    element,
                    MAX_TIME_VALUE as u16,
                    PRE_PROCESS as u16,
                )
            });
            assert_ne!(result & COLLISION as u16, 0);
            assert!(battle::get(trail).state.collide.is_none());
            assert_ne!(
                battle::get(trail).state.flags & (NONSOLID | DISAPPEARING) as u16,
                0
            );
            assert_eq!(enemy.descriptor_mut().stats.ship_info.crew_level, 8);
        }
    })
}

#[test]
fn napalm_and_horn_collide_with_battle_objects_without_optional_callback_skips() {
    battle_context::run(|_| {
        // The non-solid categories deliberately have no collision callback, just
        // like their constructors. Solid categories use the live collision code.
        for (flags, hp, mass, damage) in [
            (PLAYER_SHIP, 8, 7, true),
            (0, 1, 3, true),           // asteroid
            (0, 200, 200, false),      // planet
            (FINITE_LIFE, 3, 1, true), // missile
            (FINITE_LIFE, 1, 1, true), // laser
            (FINITE_LIFE | CREW_OBJECT, 1, 0, true),
            (FINITE_LIFE | NONSOLID, 1, 1, false), // blast/rubble/ion trail
            (FINITE_LIFE | DISAPPEARING, 1, 1, false),
        ] {
            for napalm in [false, true] {
                let _battle = Battle::new(16);
                {
                    let mut ship = Ship::with_frames(
                        &_battle,
                        SPECIES_ID_THRADDASH_ID,
                        0,
                        [16, 16, 10],
                        [4, 4],
                    );
                    let mut target = Ship::with_frames(
                        &_battle,
                        SPECIES_ID_THRADDASH_ID,
                        1,
                        [16, 16, 10],
                        [4, 4],
                    );
                    let weapon = if napalm {
                        let trail = burn(&mut ship);
                        hooks::invoke_element(
                            battle::get(trail)
                                .state
                                .pre
                                .unwrap_or_else(|| panic!("installed napalm callback")),
                            trail,
                        );
                        ship.make_opaque(2);
                        trail
                    } else {
                        let horn = fire(&mut ship).unwrap();
                        battle::get_mut(horn).state.next = battle::get(horn).state.current.clone();
                        ship.make_opaque(1);
                        horn
                    };
                    battle::get_mut(weapon).state.flags &= !(APPEARING as u16);
                    battle::get_mut(weapon).state.flags |= PRE_PROCESS as u16;
                    battle::get_mut(weapon)
                        .intersect_control
                        .intersect_stamp
                        .origin = Point { x: 1000, y: 1000 };
                    battle::get_mut(weapon).intersect_control.end_point =
                        Point { x: 1000, y: 1000 };
                    battle::get_mut(weapon)
                        .intersect_control
                        .intersect_stamp
                        .frame = battle::get(weapon).state.next.image.frame.raw();
                    target.make_opaque(0);
                    let t = target.id;
                    battle::get_mut(t).state.flags = flags as u16 | PRE_PROCESS as u16;
                    battle::get_mut(t).state.life = NORMAL_LIFE as u16;
                    battle::get_mut(t).state.hits = hp;
                    battle::get_mut(t).state.mass = mass;
                    battle::get_mut(t).state.collide = if flags & (NONSOLID | DISAPPEARING) == 0 {
                        Some(uqm_engine::battle::CollisionHook::Native(
                            uqm_engine::battle::motion::collision,
                        ))
                    } else {
                        None
                    };
                    battle::get_mut(t).intersect_control = battle::get(weapon).intersect_control;
                    battle::get_mut(t).intersect_control.intersect_stamp.frame =
                        target.raw_frame(0, 0);
                    let context =
                        uqm_engine::graphics::context::LoadedContext::create(c"collision fixture");
                    let old_context = uqm_engine::graphics::menu::select(Some(context.context()));
                    crate::battle_context::with(|cx| {
                        let next = Some(target.id);
                        let element = weapon;
                        uqm_modes::battle::process_native::process_collisions(
                            cx,
                            next,
                            element,
                            MAX_TIME_VALUE as u16,
                            PRE_PROCESS as u16,
                        )
                    });
                    uqm_engine::graphics::menu::select(old_context);
                    drop(context);
                    let expected = if damage {
                        hp - if napalm { 2.min(hp) } else { 1 }
                    } else {
                        hp
                    };
                    assert_eq!(
                        battle::get(t).state.hits,
                        expected,
                        "flags={flags:x} napalm={napalm}"
                    );
                    assert!(battle::get(weapon).state.collide.is_some());
                }
            }
        }
    })
}

#[path = "support/hooks.rs"]
mod hooks;
