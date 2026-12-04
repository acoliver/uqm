//! Exercise Syreen descriptor registration and callbacks against the linked engine.
#![forbid(unsafe_code)]

#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;
use battle::*;

use std::ffi::CStr;
use uqm_engine::battle::ai_constants::{ENEMY_SHIP_INDEX, FIRES_FORE, IGNORE_SIMILAR, SPECIAL};
use uqm_engine::battle::flags::{APPEARING, CREW_IMMUNE, FINITE_LIFE, NONSOLID, PLAYER_SHIP};
use uqm_engine::battle::Concern;
use uqm_engine::battle::ElementId;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::velocity::VelocityDesc;
use uqm_engine::species::species_id::SPECIES_ID_SYREEN_ID;

/// The queue holds exactly the elements a test creates, so a test can also
/// exhaust the allocator.
const QUEUE_SLOTS: u16 = 6;

use battle::Battle as Battlefield;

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

#[test]
fn descriptor_matches_the_c_race_data() {
    battle_context::run(|_| {
        {
            let desc = descriptor(SPECIES_ID_SYREEN_ID);
            assert!(std::ptr::eq(
                desc.race.unwrap(),
                descriptor(SPECIES_ID_SYREEN_ID).race.unwrap()
            ));
            assert_eq!(desc.stats.ship_info.ship_flags, FIRES_FORE as u16);
            assert_eq!(desc.stats.ship_info.ship_cost, 13);
            assert_eq!(desc.stats.ship_info.crew_level, 12);
            assert_eq!(desc.stats.ship_info.max_crew, 42);
            assert_eq!(desc.stats.ship_info.energy_level, 16);
            assert_eq!(desc.stats.ship_info.max_energy, 16);
            let text = |p: Option<&'static CStr>| p.unwrap();
            assert_eq!(text(desc.resources.strings), c"ship.syreen.text");
            assert_eq!(text(desc.resources.icons), c"ship.syreen.icons");
            assert_eq!(text(desc.resources.melee_icon), c"ship.syreen.meleeicons");
            assert_eq!(desc.fleet.strength, 0);
            assert_eq!((desc.fleet.known_loc.x, desc.fleet.known_loc.y), (0, 0));

            let c = desc.stats.characteristics;
            assert_eq!(
                (c.max_thrust, c.thrust_increment, c.energy_regeneration),
                (36, 9, 1)
            );
            assert_eq!(
                (c.weapon_energy_cost, c.special_energy_cost, c.energy_wait),
                (1, 5, 6)
            );
            assert_eq!((c.turn_wait, c.thrust_wait, c.weapon_wait), (1, 1, 8));
            assert_eq!((c.special_wait, c.ship_mass), (20, 2));

            for (i, size) in ["large", "medium", "small"].iter().enumerate() {
                assert_eq!(
                    text(desc.resources.ship[i]).to_str().unwrap(),
                    format!("ship.syreen.graphics.penetrator.{size}")
                );
                assert_eq!(
                    text(desc.resources.weapon[i]).to_str().unwrap(),
                    format!("ship.syreen.graphics.dagger.{size}")
                );
                assert!(desc.resources.special[i].is_none());
            }
            assert_eq!(
                text(desc.resources.captain),
                c"ship.syreen.graphics.captain"
            );
            assert_eq!(text(desc.resources.victory), c"ship.syreen.ditty");
            assert_eq!(text(desc.resources.sounds), c"ship.syreen.sounds");

            // MISSILE_SPEED * MISSILE_LIFE * 2 / 3 with MISSILE_SPEED = 120
            assert_eq!(desc.stats.intelligence.weapon_range, 800);
            assert_eq!(desc.stats.intelligence.maneuverability, 0);
            assert!(!desc.callbacks()[4].is_empty());
            assert!(!desc.callbacks()[2].is_empty());
            assert!(!desc.callbacks()[3].is_empty());
            assert!(desc.callbacks()[1].is_empty());
            assert!(desc.callbacks()[0].is_empty());
        }
    })
}

#[test]
fn dagger_is_launched_with_the_c_missile_block() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(QUEUE_SLOTS + 5);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 0);
            ship.ship_mut().state.facing = 4;
            ship.element_mut().state.next.location = Point { x: 1000, y: 2000 };
            let slots = ship.weapon(1);
            let daggers = [slots[0].expect("allocated weapon")];

            let dagger = daggers[0];
            assert_eq!(battle::get(dagger).state.life, 10);
            assert_eq!(battle::get(dagger).state.hits, 1);
            assert_eq!(battle::get(dagger).state.mass, 2);
            assert_eq!(battle::get(dagger).state.thrust, 3);
            assert_ne!(battle::get(dagger).state.flags & IGNORE_SIMILAR as u16, 0);
            assert!(battle::get(dagger).state.pre.is_none());
            // DISPLAY_TO_WORLD (30) world units per tick along the ship facing.
            assert_eq!(
                velocity_fields(&battle::get(dagger).state.velocity),
                velocity_toward(120, 4)
            );
            battle_context::dispose(daggers[0]);
        }
    })
}

#[test]
fn song_needs_the_special_key_a_ready_cooldown_and_energy() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(QUEUE_SLOTS + 5);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 0);

            ship.ship_mut().state.status = 0;
            ship.postprocess();
            assert!(battle::tail().is_none());
            assert_eq!(ship.ship_mut().state.special_counter, 0);

            ship.ship_mut().state.status = SPECIAL as u16;
            ship.ship_mut().state.special_counter = 3;
            ship.postprocess();
            assert!(battle::tail().is_none());
            assert_eq!(ship.ship_mut().state.special_counter, 3);
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 16);

            // Too little energy: the engine records the shortage and nothing starts.
            ship.ship_mut().state.special_counter = 0;
            ship.descriptor_mut().stats.ship_info.energy_level = 4;
            ship.postprocess();
            assert!(battle::tail().is_none());
            assert_eq!(ship.ship_mut().state.special_counter, 0);
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 4);
        }
    })
}

#[test]
fn song_pays_energy_and_queues_the_deferred_scan() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(QUEUE_SLOTS + 5);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 0);
            ship.element_mut().state.next.location = Point { x: 1234, y: 4321 };
            ship.ship_mut().state.status = SPECIAL as u16;
            ship.postprocess();

            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 16 - 5);
            assert_eq!(ship.ship_mut().state.special_counter, 20);
            let scan = battle::tail().unwrap();
            assert_eq!(
                battle::get(scan).state.flags,
                (APPEARING | NONSOLID | FINITE_LIFE) as u16
            );
            assert_eq!(battle::get(scan).state.life, 0);
            assert_eq!(battle::get(scan).state.player, 0);
            assert_eq!(
                (
                    battle::get(scan).state.next.location.x,
                    battle::get(scan).state.next.location.y
                ),
                (1234, 4321)
            );
            assert_eq!(battle::get(scan).parent, ship.element_mut().parent);
            assert!(battle::get(scan).target.is_none());
            assert!(battle::get(scan).state.death.is_some());

            // The song cannot be restarted during the cooldown.
            ship.postprocess();
            assert_eq!(ship.descriptor_mut().stats.ship_info.energy_level, 16 - 5);
            assert_eq!(battle::tail(), Some(scan));
        }
    })
}

fn enter_battle(ship: &mut Ship<'_>, location: Point, crew: u16) {
    ship.element_mut().state.next.location = location;
    ship.element_mut().state.set_hit_points(crew);
    ship.descriptor_mut().stats.ship_info.crew_level = crew;
    ship.queue();
}

/// The scan the song queues, ready to be run as the element's death function.
fn queued_scan(ship: &mut Ship) -> (ElementId, uqm_engine::battle::ElementHook) {
    ship.ship_mut().state.status = SPECIAL as u16;
    ship.postprocess();
    let scan = battle::tail().unwrap_or_else(|| panic!("queued scan"));
    (
        scan,
        battle::get(scan)
            .state
            .death
            .unwrap_or_else(|| panic!("scan has a death hook")),
    )
}

#[test]
fn deferred_scan_requeues_nothing_and_leaves_out_of_range_crews_alone() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(QUEUE_SLOTS + 5);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 0);
            ship.element_mut().state.next.location = Point { x: 5000, y: 5000 };
            let (scan, run_scan) = queued_scan(&mut ship);

            // Queue candidates the scan must skip: a far ship, a friendly ship, a
            // ship with a single crew member, and a non-ship element.
            let mut far = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 1);
            enter_battle(
                &mut far,
                Point {
                    x: 5000 + 4 * 209,
                    y: 5000,
                },
                10,
            );
            let mut friend = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 0);
            enter_battle(&mut friend, Point { x: 5100, y: 5000 }, 10);
            let mut last_crew = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 1);
            enter_battle(&mut last_crew, Point { x: 5100, y: 5000 }, 1);
            let mut shot = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 1);
            shot.element_mut().state.flags = 0;
            enter_battle(&mut shot, Point { x: 5100, y: 5000 }, 10);

            let before = (battle::head(), battle::tail());
            hooks::invoke_element(run_scan, scan);
            assert_eq!(
                (battle::head(), battle::tail()),
                before,
                "nothing was queued"
            );
            for handle in walk_queue() {
                let queued = handle;
                if battle::get(queued).state.flags & PLAYER_SHIP as u16 != 0 {
                    let crew = battle::get(queued).state.hits;
                    assert!(matches!(crew, 1 | 10), "crew {crew}");
                }
            }
        }
    })
}

fn walk_queue() -> Vec<ElementId> {
    let mut handles = Vec::new();
    let mut cursor = battle::head();
    while let Some(handle) = cursor {
        handles.push(handle);
        cursor = battle::succ(handle);
    }
    handles
}

#[test]
fn deferred_scan_survives_a_ship_in_range_when_no_crew_elements_are_available() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(QUEUE_SLOTS + 5);
        {
            let mut ship = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 0);
            ship.element_mut().state.next.location = Point { x: 5000, y: 5000 };
            let (scan, run_scan) = queued_scan(&mut ship);

            // A ship at the edge of the abandon range reaches AbandonShip. With
            // the allocator exhausted it has no element to spawn crew members
            // with, so the scan has to finish with the queue and crew untouched.
            let mut victim = Ship::bare(&_battle, SPECIES_ID_SYREEN_ID, 1);
            enter_battle(
                &mut victim,
                Point {
                    x: 5000 + 4 * 208,
                    y: 5000,
                },
                10,
            );
            let mut ghosts = Vec::new();
            while let Some(handle) = crate::battle_context::with(|cx| cx.alloc_element()) {
                ghosts.push(handle);
            }
            let before = walk_queue();
            hooks::invoke_element(run_scan, scan);
            assert_eq!(walk_queue(), before);
            assert_eq!(battle::get(before[1]).state.hits, 10);
            for handle in ghosts {
                battle_context::dispose(handle);
            }
        }
    })
}

struct Duel<'a> {
    ship: Ship<'a>,
    enemy: Ship<'a>,
    concerns: [Concern; 4],
}

impl<'a> Duel<'a> {
    fn new(_battle: &'a Battle, which_turn: u16) -> Self {
        let mut duel = Self {
            ship: Ship::bare(_battle, SPECIES_ID_SYREEN_ID, 0),
            enemy: Ship::bare(_battle, SPECIES_ID_SYREEN_ID, 1),
            concerns: Default::default(),
        };
        duel.enemy.element_mut().state.hits = 5;
        let slot = &mut duel.concerns[ENEMY_SHIP_INDEX as usize];
        slot.object = Some(duel.enemy.id);
        slot.which_turn = which_turn;
        duel
    }

    fn run(&mut self) {
        // A zero concern count leaves only the Syreen decision to run.
        {
            self.ship.think(self.ship.id, &mut self.concerns, 0);
        }
    }

    fn input(&mut self) -> u8 {
        self.ship.ship_mut().state.input
    }
}

#[test]
fn ai_sings_only_when_it_can_drain_a_reachable_crew() {
    battle_context::run(|_| {
        let _battle = Battlefield::new(QUEUE_SLOTS + 5);
        {
            let special = SPECIAL as u8;

            let mut duel = Duel::new(&_battle, 14);
            duel.run();
            assert_eq!(duel.input(), special);

            drop(duel);
            let mut duel = Duel::new(&_battle, 15);
            duel.ship.ship_mut().state.input = special;
            duel.run();
            assert_eq!(duel.input(), 0, "too many turns away drops the request");

            drop(duel);
            let mut duel = Duel::new(&_battle, 14);
            duel.ship.ship_mut().state.special_counter = 1;
            duel.ship.ship_mut().state.input = special;
            duel.run();
            assert_eq!(duel.input(), 0, "cooling down");

            drop(duel);
            let mut duel = Duel::new(&_battle, 14);
            duel.enemy.element_mut().state.hits = 1;
            duel.ship.ship_mut().state.input = special;
            duel.run();
            assert_eq!(duel.input(), 0, "nothing to take from a last crew member");

            drop(duel);
            let mut duel = Duel::new(&_battle, 14);
            duel.enemy.descriptor_mut().stats.ship_info.ship_flags = CREW_IMMUNE as u16;
            duel.ship.ship_mut().state.input = special;
            duel.run();
            assert_eq!(duel.input(), 0, "crew immune");

            // Without a target the request is left alone.
            drop(duel);
            let mut duel = Duel::new(&_battle, 14);
            duel.concerns[ENEMY_SHIP_INDEX as usize].object = None;
            duel.ship.ship_mut().state.input = special;
            duel.run();
            assert_eq!(duel.input(), special);
        }
    })
}

#[path = "support/hooks.rs"]
mod hooks;
