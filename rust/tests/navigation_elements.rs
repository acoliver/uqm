#![forbid(unsafe_code)]
#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;

use battle::{Battle, NativeFrameSet as NativeFrames, Object};
use uqm_engine::battle::flags::{CHANGING, DISAPPEARING, NONSOLID};
use uqm_engine::battle::{ElementHook, ElementId};
use uqm_engine::graphics::geometry::Point;
use uqm_engine::world::queues::IpGroup;
use uqm_modes::navigation::interplanetary;

fn transition_hook() -> ElementHook {
    ElementHook::Native(uqm_modes::navigation::hyper_encounters::transition)
}

fn call_transition(id: ElementId) {
    {
        crate::battle_context::with(|cx| {
            uqm_modes::battle::process_native::invoke_element::invoke_element(
                cx,
                transition_hook(),
                id,
            );
        });
    }
}

#[test]
#[serial_test::serial]
fn encounter_transition_preserves_frame_cadence_and_completion() {
    battle_context::run(|_| {
        let owner = Battle::new(8);
        let frames = NativeFrames::new(12);
        let mut element = Object::new(&owner);
        {
            let mut record = element.element_mut();
            record.state.flags = DISAPPEARING as u16;
            record.state.current.image.frames = uqm_engine::battle::frames::Frames::shared(
                uqm_engine::battle::frames::SharedFrames::Fixture(0),
                frames.array(),
            );
            record.state.current.image.frame = frames.selection(10);
            record.state.next = record.state.current.clone();
            record.state.set_turn_wait(1);
            record.state.death = Some(transition_hook());
        }
        call_transition(element.id);
        {
            let record = element.element_mut();
            assert_eq!(record.state.flags & DISAPPEARING as u16, 0);
            assert_eq!(record.state.life_span(), 1);
            assert_eq!(record.state.turn_wait(), 0);
            assert_eq!(record.state.next.image.frame.raw(), frames.frame(10));
        }
        call_transition(element.id);
        {
            let mut record = element.element_mut();
            assert_eq!(record.state.turn_wait(), 1);
            assert_eq!(record.state.next.image.frame.raw(), frames.frame(11));
            record.state.current = record.state.next.clone();
            record.state.set_turn_wait(0);
        }
        call_transition(element.id);
        {
            let mut record = element.element_mut();
            assert!(record.state.death.is_none());
            record.state.set_hit_points(1);
            record.state.set_turn_wait(0);
            record.state.current.image.frame = frames.selection(0);
        }
        call_transition(element.id);
        {
            assert_eq!(
                element.element_mut().state.next.image.frame.raw(),
                frames.frame(11)
            );
        }
    });
}

#[test]
#[serial_test::serial]
fn interplanetary_flagship_keeps_motion_and_native_hooks() {
    battle_context::run(|_| {
        let _owner = Battle::new(8);
        let frames = NativeFrames::new(16);
        {
            let mut solar = crate::battle_context::with(|cx| {
                uqm_modes::planets::solar_system::SolarSystem::new(cx.world, uqm_engine::StarId(0))
            });
            solar.sys.sun.radius = 128 << 6;
            let old_race = crate::battle_context::with(|cx| cx.world.encounter_race);
            crate::battle_context::with(|cx| cx.world.encounter_race = -1);
            let old_stamp = crate::battle_context::with(|cx| cx.world.data.game.ship_stamp);
            let old_location = crate::battle_context::with(|cx| cx.world.data.game.ip_location);
            let old_velocity = crate::battle_context::with(|cx| cx.world.data.game.velocity);
            crate::battle_context::with(|cx| cx.world.data.game.ship_stamp.frame = frames.frame(0));
            crate::battle_context::with(|cx| {
                cx.world.data.game.ship_stamp.origin = Point { x: 80, y: 60 }
            });
            crate::battle_context::with(|cx| {
                cx.world.data.game.ip_location = Point { x: 100, y: 200 }
            });
            let mut velocity = old_velocity;
            velocity.set_components(20, -30);
            crate::battle_context::with(|cx| cx.world.data.game.velocity = velocity);
            crate::battle_context::with(|cx| {
                solar.refresh_frame(cx);
                interplanetary::do_missions(cx);
                let flagship = cx.elements().head().expect("spawned flagship");
                let state = cx.element(flagship);
                let Some(ElementHook::Native(pre)) = state.pre else {
                    panic!("flagship preprocess must be Native");
                };
                assert!(matches!(
                    state.collide,
                    Some(uqm_engine::battle::CollisionHook::Native(_))
                ));
                uqm_modes::battle::process_native::invoke_element::invoke_element(
                    cx,
                    ElementHook::Native(pre),
                    flagship,
                );
                assert_eq!(cx.element(flagship).thrust, 41);
            });
            let location = crate::battle_context::with(|cx| cx.world.data.game.ip_location);
            assert_eq!(location.x, 120);
            assert_eq!(location.y, 170);
            crate::battle_context::with(|cx| cx.world.data.game.ship_stamp = old_stamp);
            crate::battle_context::with(|cx| cx.world.data.game.ip_location = old_location);
            crate::battle_context::with(|cx| cx.world.data.game.velocity = old_velocity);
            crate::battle_context::with(|cx| cx.world.encounter_race = old_race);
        }
    });
}

#[test]
#[serial_test::serial]
fn interplanetary_group_preserves_parent_and_updates_its_own_record() {
    battle_context::run(|_| {
        let _owner = Battle::new(8);
        let frames = NativeFrames::new(16);
        {
            let mut solar = crate::battle_context::with(|cx| {
                uqm_modes::planets::solar_system::SolarSystem::new(cx.world, uqm_engine::StarId(0))
            });
            solar.sys.sun.radius = 128 << 6;
            solar.sys.sun.num_planets = 1;
            solar.sys.planets[0].image.origin = Point { x: 80, y: 60 };
            solar.sys.planets[0].num_planets = 1;
            solar.enter_inner(0);
            solar.select_body(uqm_engine::world::generation::Body::Moon { planet: 0, moon: 0 });
            let old_race = crate::battle_context::with(|cx| cx.world.encounter_race);
            let old_stamp = crate::battle_context::with(|cx| cx.world.data.game.ship_stamp);
            let old_location = crate::battle_context::with(|cx| cx.world.data.game.ip_location);
            let old_stars = crate::battle_context::with(|cx| cx.kernel.stars_in_space);
            let group_id = crate::battle_context::with(|cx| {
                let mut queue = cx.world.ip_groups();
                queue.reinit();
                let id = queue.alloc().unwrap();
                let group = queue.get_mut(id);
                group.race_id = 0;
                group.group_id = 7;
                group.in_system = 1;
                group.dest_loc = 1;
                group.task = IpGroup::ON_STATION | IpGroup::IGNORE_FLAGSHIP;
                group.loc = Point { x: 300, y: 400 };
                group.melee_icon = frames.frame(0);
                queue.put(id);
                id
            });
            let group = || crate::battle_context::with(|cx| *cx.world.ip_groups().record(group_id));
            crate::battle_context::with(|cx| cx.world.encounter_race = -1);
            crate::battle_context::with(|cx| cx.kernel.stars_in_space = frames.frame(0));
            crate::battle_context::with(|cx| cx.world.data.game.ship_stamp.frame = frames.frame(0));
            crate::battle_context::with(|cx| {
                cx.world.data.game.ip_location = Point { x: 100, y: 200 }
            });
            crate::battle_context::with(|cx| {
                solar.refresh_frame(cx);
                interplanetary::do_missions(cx);
                let flagship = cx.elements().head().expect("spawned flagship");
                assert_eq!(cx.element(flagship).turn, 1);
                let id = cx.elements().succ(flagship).expect("spawned group");
                assert_eq!(cx.parent(id), uqm_engine::battle::Parent::IpGroup(group_id));
                let state = cx.element(id);
                assert_eq!(cx.frame_number(state.current.image.frame.view()), 1);
                let hook = state.death.expect("group movement hook");
                assert!(matches!(hook, ElementHook::Native(_)));
                uqm_modes::battle::process_native::invoke_element::invoke_element(cx, hook, id);
                assert_eq!(cx.element(id).flags & CHANGING as u16, CHANGING as u16);
                assert_eq!(cx.element(id).flags & NONSOLID as u16, NONSOLID as u16);
                assert_eq!(cx.parent(id), uqm_engine::battle::Parent::IpGroup(group_id));
            });
            assert_ne!((group().loc.x, group().loc.y), (300, 400));
            assert_eq!(group().sys_loc, 0);
            assert_eq!(group().group_id, 7);
            crate::battle_context::with(|cx| {
                // Each admitted solar frame supplies its geometry, as the old shared context did.
                solar.refresh_frame(cx);
                let flagship = cx.elements().head().expect("spawned flagship");
                let id = cx.elements().succ(flagship).expect("spawned group");
                let hook = cx.element(id).death.expect("group movement hook");
                cx.world.ip_groups().get_mut(group_id).sys_loc = 1;
                uqm_modes::battle::process_native::invoke_element::invoke_element(cx, hook, id);
                assert_eq!(
                    cx.element(id).flags & (DISAPPEARING | NONSOLID) as u16,
                    0,
                    "a group returning to the flagship's location must become collidable"
                );
            });
            crate::battle_context::with(|cx| interplanetary::notify_others(cx, 0, 2));
            assert_eq!(group().dest_loc, 2);
            assert_ne!(group().task & IpGroup::IGNORE_FLAGSHIP, 0);
            crate::battle_context::with(|cx| cx.world.ip_groups().reinit());
            crate::battle_context::with(|cx| cx.world.data.game.ship_stamp = old_stamp);
            crate::battle_context::with(|cx| cx.world.data.game.ip_location = old_location);
            crate::battle_context::with(|cx| cx.kernel.stars_in_space = old_stars);
            crate::battle_context::with(|cx| cx.world.encounter_race = old_race);
        }
    });
}

#[test]
fn notifications_change_only_the_supplied_unpublished_campaign() {
    use uqm_engine::{battle::Cx, world::queues::IpGroup, Game, World};
    use uqm_modes::navigation::interplanetary::notify_others;

    let mut game = Game::new();
    let mut other = World::new();
    for world in [&mut game.world, &mut other] {
        let mut groups = world.ip_groups();
        let id = groups
            .alloc()
            .unwrap_or_else(|| panic!("fixture group capacity"));
        *groups.get_mut(id) = IpGroup {
            race_id: 4,
            task: IpGroup::ON_STATION | IpGroup::IGNORE_FLAGSHIP,
            orbit_pos: 6,
            dest_loc: 3,
            ..Default::default()
        };
        groups.put(id);
    }
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let rng_before = cx.world.random.seed();
    notify_others(&mut cx, 4, 2);
    let id = cx
        .world
        .ip_groups_ref()
        .head()
        .unwrap_or_else(|| panic!("fixture group"));
    assert_eq!(cx.world.ip_groups_ref().get(id).dest_loc, 2);
    notify_others(&mut cx, 4, 0);
    let group = *cx.world.ip_groups_ref().get(id);
    assert_eq!(
        (group.task, group.orbit_pos, group.dest_loc),
        (IpGroup::ON_STATION, 2, 0)
    );
    assert_eq!(
        cx.world.random.seed(),
        rng_before,
        "targeted notifications must not draw RNG"
    );
    let groups = other.ip_groups_ref();
    let id = groups
        .head()
        .unwrap_or_else(|| panic!("other campaign group"));
    let group = groups.get(id);
    assert_eq!(
        (group.task, group.orbit_pos, group.dest_loc),
        (IpGroup::ON_STATION | IpGroup::IGNORE_FLAGSHIP, 6, 3)
    );
}

#[test]
fn all_clear_uses_the_supplied_rng_and_preserves_reforming_groups() {
    use uqm_engine::{battle::Cx, world::queues::IpGroup, Game};
    use uqm_modes::navigation::interplanetary::notify_others;

    let mut game = Game::new();
    for (race, task, dest, orbit, counter) in [
        (4, IpGroup::EXPLORE, 0, 3, 99),
        (4, IpGroup::FLEE | IpGroup::REFORM_GROUP, 2, 5, 17),
        (5, IpGroup::EXPLORE, 1, 4, 33),
    ] {
        let mut groups = game.world.ip_groups();
        let id = groups
            .alloc()
            .unwrap_or_else(|| panic!("fixture group capacity"));
        *groups.get_mut(id) = IpGroup {
            race_id: race,
            task,
            dest_loc: dest,
            orbit_pos: orbit,
            group_counter: counter,
            ..Default::default()
        };
        groups.put(id);
    }
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut stream = cx.world.random.clone();
    notify_others(&mut cx, 4, u8::MAX);
    let orbit = (stream.next_random() & 15) as u8;
    let revolutions = uqm_engine::world::queues::MAX_REVOLUTIONS as u16;
    let counter = (stream.next_random() as u16 % revolutions) << 4;
    assert_eq!(
        cx.world.random.seed(),
        stream.seed(),
        "two draws, both for the explorer"
    );
    let groups = cx.world.ip_groups_ref();
    let first = groups.head().unwrap_or_else(|| panic!("exploring group"));
    let second = groups
        .succ(first)
        .unwrap_or_else(|| panic!("reforming group"));
    let third = groups
        .succ(second)
        .unwrap_or_else(|| panic!("unrelated race"));
    let first = groups.get(first);
    assert_eq!(first.task, IpGroup::EXPLORE | IpGroup::IGNORE_FLAGSHIP);
    assert_eq!(
        (first.dest_loc, first.orbit_pos, first.group_counter),
        (3, orbit, counter)
    );
    let second = groups.get(second);
    assert_eq!(
        second.task,
        IpGroup::FLEE | IpGroup::REFORM_GROUP | IpGroup::IGNORE_FLAGSHIP
    );
    assert_eq!(
        (second.dest_loc, second.orbit_pos, second.group_counter),
        (2, 5, 17)
    );
    let third = groups.get(third);
    assert_eq!(third.task, IpGroup::EXPLORE);
    assert_eq!(
        (third.dest_loc, third.orbit_pos, third.group_counter),
        (1, 4, 33)
    );
}
