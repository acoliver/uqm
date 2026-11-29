//! Parent characterization of running and finishing a battle: crew and energy
//! presentation, ordered collision hooks, exhausted AI prediction, species
//! callback evidence, campaign successor selection, admission and teardown.
#![forbid(unsafe_code)]

#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;

use battle::{Battle, PoolElement, Ship};
use std::cell::RefCell;
use uqm_engine::battle::flags::{CREW_OBJECT, PLAYER_SHIP};
use uqm_engine::battle::services::PrimitiveServices;
use uqm_engine::battle::views::FrameSelection;
use uqm_engine::battle::{CollisionHook, Cx, ElementId, RaceDesc, ShipId};
use uqm_engine::graphics::geometry::{Point, Rect};
use uqm_engine::species::species_id::SPECIES_ID_ARILOU_ID;
use uqm_engine::species::Species;
use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, IN_BATTLE};
use uqm_engine::world::activity::activity_kinds::{IN_ENCOUNTER, SUPER_MELEE};

thread_local! {
    static PRESENTED: RefCell<Vec<(i16, i16)>> = const { RefCell::new(Vec::new()) };
    static LIFECYCLE: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// A HUD that draws nothing.
struct SilentHud;
impl PrimitiveServices for SilentHud {
    fn draw_statistics(&self, _: &mut Cx<'_>, _: ShipId, _: i16, _: i16) {}
    fn init_ship_status(&self, _: &mut Cx<'_>, _: ShipId, _: Option<Rect>) {}
    fn silhouette_at(&self, _: &mut Cx<'_>, _: ElementId, _: Point, _: FrameSelection, _: u8) {}
}

/// A HUD that records each crew/energy delta it is asked to show.
struct RecordingHud;
impl PrimitiveServices for RecordingHud {
    fn draw_statistics(&self, _: &mut Cx<'_>, _: ShipId, crew: i16, energy: i16) {
        PRESENTED.with(|presented| presented.borrow_mut().push((crew, energy)));
    }
    fn init_ship_status(&self, _: &mut Cx<'_>, _: ShipId, _: Option<Rect>) {}
    fn silhouette_at(&self, _: &mut Cx<'_>, _: ElementId, _: Point, _: FrameSelection, _: u8) {}
}

static SILENT_HUD: SilentHud = SilentHud;
static RECORDING_HUD: RecordingHud = RecordingHud;

/// What one crew/energy sequence leaves on the combatant.
#[derive(Debug, PartialEq, Eq)]
struct Stats {
    accepted: Vec<bool>,
    hits: u16,
    crew_level: u16,
    energy_level: u8,
    low_on_energy: bool,
    energy_counter: u8,
}

fn owned_ship(cx: &mut Cx<'_>) -> (ShipId, ElementId) {
    let ship = {
        let mut ships = cx.kernel.ships(0);
        let link = ships
            .alloc()
            .unwrap_or_else(|| panic!("fixture ship allocation"));
        let ship = ships.ship_id(link);
        ships.put(link);
        ship
    };
    let mut descriptor = uqm_engine::battle::record::RaceDescriptor::EMPTY;
    descriptor.stats.ship_info.crew_level = 10;
    descriptor.stats.ship_info.max_crew = 10;
    descriptor.stats.ship_info.energy_level = 12;
    descriptor.stats.ship_info.max_energy = 20;
    descriptor.stats.characteristics.energy_wait = 7;
    cx.attach_descriptor(ship, RaceDesc::fixture(Box::new(descriptor)));
    let element = cx
        .alloc_element()
        .unwrap_or_else(|| panic!("fixture element allocation"));
    cx.element_mut(element).flags = PLAYER_SHIP as u16;
    cx.element_mut(element).hits = 10;
    cx.set_parent(element, Some(ship));
    cx.set_ship_element(ship, Some(element));
    cx.put(element);
    (ship, element)
}

/// Run the same crew/energy changes with `hud` (or the production HUD).
fn stats_with(hud: Option<&'static dyn PrimitiveServices>) -> (Stats, Vec<(i16, i16)>) {
    PRESENTED.with(|presented| presented.borrow_mut().clear());
    let mut game = uqm_engine::Game::new();
    game.kernel.reset_element_capacity(4);
    for side in 0..2 {
        game.kernel.reset_ship_capacity(side, 4);
    }
    uqm_modes::battle::services::install(&mut game.kernel);
    if let Some(hud) = hud {
        game.kernel.install_primitive_services(hud);
    }
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let (ship, element) = owned_ship(&mut cx);
    let accepted = vec![
        cx.delta_energy(element, 10),
        cx.delta_energy(element, -21),
        cx.delta_crew(element, -3),
        cx.delta_crew(element, 5),
        cx.delta_crew(element, -10),
    ];
    let info = cx.race_stats(ship).ship_info;
    let state = cx.ship_state(ship);
    let stats = Stats {
        accepted,
        hits: cx.element(element).hits,
        crew_level: info.crew_level,
        energy_level: info.energy_level,
        low_on_energy: state.status & uqm_engine::battle::flags::LOW_ON_ENERGY as u16 != 0,
        energy_counter: state.energy_counter,
    };
    (stats, PRESENTED.with(|presented| presented.take()))
}

#[test]
fn hud_presenter_decides_the_committed_crew_and_energy() {
    let (production, _) = stats_with(None);
    let (silent, _) = stats_with(Some(&SILENT_HUD));
    let (recorded, deltas) = stats_with(Some(&RECORDING_HUD));
    println!("U12 HUD production={production:?}");
    println!("U12 HUD silent={silent:?}");
    println!("U12 HUD recording={recorded:?} deltas={deltas:?}");
    // The production HUD writes the drawn levels back into the descriptor.
    assert_eq!(
        production,
        Stats {
            accepted: vec![true, false, true, true, false],
            hits: 0,
            crew_level: 0,
            energy_level: 20,
            low_on_energy: true,
            energy_counter: 7,
        }
    );
    // Defect: a HUD that does not write back leaves the levels where they were,
    // and the overheal clamp then reads the stale crew level.
    assert_eq!(silent, recorded);
    assert_eq!(
        recorded,
        Stats {
            accepted: vec![true, false, true, true, false],
            hits: 0,
            crew_level: 10,
            energy_level: 12,
            low_on_energy: true,
            energy_counter: 7,
        }
    );
    assert_eq!(deltas, [(0, 8), (-3, 0), (0, 0), (-10, 0)]);
}

#[test]
fn first_collision_callback_replaces_the_second_before_it_is_read() {
    fn stale(_: &mut Cx<'_>, _: ElementId, _: &mut Point, _: ElementId, _: &mut Point) {
        panic!("second collision hook was read before the first callback ran");
    }

    fn replacement(
        cx: &mut Cx<'_>,
        me: ElementId,
        mine: &mut Point,
        other: ElementId,
        theirs: &mut Point,
    ) {
        assert_eq!((cx.element(me).hits, cx.element(other).hits), (0, 1));
        assert_eq!((mine.x, theirs.x), (41, 31));
        cx.element_mut(me).hits = 2;
        mine.x = 51;
        theirs.x = 61;
    }

    fn replace_second(
        cx: &mut Cx<'_>,
        me: ElementId,
        mine: &mut Point,
        other: ElementId,
        theirs: &mut Point,
    ) {
        assert_eq!((cx.element(me).hits, cx.element(other).hits), (0, 0));
        cx.element_mut(me).hits = 1;
        cx.element_mut(other).collide = Some(CollisionHook::Native(replacement));
        mine.x = 31;
        theirs.x = 41;
    }

    battle_context::run(|_| {
        for test_is_player in [false, true] {
            let _battle = Battle::new(2);
            let a = PoolElement::new();
            let b = PoolElement::new();
            let (first, second) = if test_is_player {
                (b.id, a.id)
            } else {
                (a.id, b.id)
            };
            battle::get_mut(first).state.collide = Some(CollisionHook::Native(replace_second));
            battle::get_mut(second).state.collide = Some(CollisionHook::Native(stale));
            let mut pa = Point { x: 11, y: 12 };
            let mut pb = Point { x: 21, y: 22 };
            battle_context::with(|cx| {
                uqm_modes::battle::process_native::invoke_collision::invoke_pair(
                    cx,
                    a.id,
                    &mut pa,
                    b.id,
                    &mut pb,
                    test_is_player,
                );
            });
            assert_eq!(
                (battle::get(a.id).state.hits, battle::get(b.id).state.hits),
                if test_is_player { (2, 1) } else { (1, 2) }
            );
            assert_eq!(
                (pa.x, pb.x),
                if test_is_player { (51, 61) } else { (61, 51) }
            );
            assert_eq!((pa.y, pb.y), (12, 22));
        }
    });
}

#[test]
fn exhausted_prediction_draws_nothing_and_leaves_the_pool_as_it_was() {
    battle_context::run(|_| {
        for capacity in [2, 3] {
            let battle = Battle::new(capacity);
            {
                let mut ship = Ship::new(&battle, SPECIES_ID_ARILOU_ID, 0);
                let mut target = Ship::new(&battle, SPECIES_ID_ARILOU_ID, 1);
                ship.element_mut().state.current.location = Point { x: 2900, y: 1000 };
                target.element_mut().state.current.location = Point { x: 3000, y: 1000 };
                let before = battle::queued();
                let (predicted, draws) = crate::battle_context::with(|cx| {
                    cx.world.random.reseed(23);
                    let live = cx.weapon_origin(ship.id);
                    let other = cx.weapon_origin(target.id);
                    let predicted = cx.ship_weapons(&live, &other, 100);
                    (predicted, draws_since(23, cx.world.random.seed()))
                });
                println!("U12 prediction capacity={capacity} hit={predicted} draws={draws}");
                assert_eq!(draws, 0, "prediction draws no RNG");
                // The prediction allocates from the same pool as real shots:
                // with no free slot it cannot see the hit.
                assert_eq!(predicted != 0, capacity == 3);
                assert_eq!(battle::queued(), before);
                let free = crate::battle_context::with(|cx| {
                    let spare = cx.alloc_element();
                    if let Some(spare) = spare {
                        cx.dispose(spare);
                    }
                    spare.is_some()
                });
                assert_eq!(free, capacity == 3);
            }
        }
    });
}

/// How many draws separate `seed` from `now`.
fn draws_since(seed: u32, now: u32) -> usize {
    let mut stream = uqm_engine::math::RandomContext::with_seed(seed);
    (0..64)
        .find(|_| {
            let reached = stream.seed() == now;
            stream.next_random();
            reached
        })
        .unwrap_or_else(|| panic!("seed {now} is not within 64 draws of {seed}"))
}

/// The registry name the trace records for each descriptor callback.
fn callback_names(species: Species, hooks: &[(usize, &'static str)]) -> String {
    let descriptor = battle::descriptor(species.id());
    let Some(race) = descriptor.race else {
        return format!("{species:?}: no race");
    };
    let name = |address: Option<usize>| match address {
        None => "none",
        Some(address) if hooks.iter().any(|(key, _)| *key == address) => {
            uqm_modes::battle::hook_registry::name_for_species(hooks, address, species.id())
        }
        Some(_) => "UNREGISTERED",
    };
    format!(
        "{species:?}: pre={} post={} weapon={} intelligence={} uninit={}",
        name(race.preprocess.map(|f| f as usize)),
        name(race.postprocess.map(|f| f as usize)),
        name(race.init_weapon.map(|f| f as usize)),
        name(race.intelligence.map(|f| f as usize)),
        name(race.uninit.map(|f| f as usize)),
    )
}

#[test]
fn every_species_callback_resolves_to_the_name_its_trace_records() {
    battle_context::run(|_| {
        let hooks = uqm_modes::battle::hook_registry::hooks();
        let table: Vec<String> = Species::ALL
            .into_iter()
            .map(|species| callback_names(species, &hooks))
            .collect();
        for line in &table {
            println!("U12 callbacks {line}");
        }
        assert_eq!(table.len(), 28);
        assert!(table.iter().all(|line| !line.ends_with("no race")));
        assert!(table.iter().all(|line| !line.contains("UNREGISTERED")));
    });
}

/// Link a ship for `player` with the given crew.
fn linked_ship(cx: &mut Cx<'_>, player: usize, crew: u16, max_crew: u16) -> ShipId {
    let mut ships = cx.kernel.ships(player);
    let link = ships
        .alloc()
        .unwrap_or_else(|| panic!("fixture ship allocation"));
    ships.put(link);
    ships.edit(link, |ship| {
        ship.player = player as i16;
        ship.crew = crew;
        ship.max_crew = max_crew;
        ship.captain = 1;
    });
    ships.ship_id(link)
}

fn set_crew(cx: &mut Cx<'_>, ship: ShipId, crew: u16) {
    let mut ships = cx.kernel.ships(usize::from(ship.side()));
    let link = ships.link(ship);
    ships.edit(link, |record| record.crew = crew);
}

fn next_encounter_ship(
    cx: &mut Cx<'_>,
    input: &uqm_engine::input::InputSession,
    last: Option<ShipId>,
    player: u16,
) -> Option<ShipId> {
    let activity = cx.world.activity_control();
    uqm_modes::battle::context_access::reader_legacy::get_encounter_star_ship_with_picker(
        cx,
        input,
        activity,
        last,
        player,
        |_, _| panic!("campaign selection does not use the melee picker"),
    )
}

#[test]
fn campaign_successors_flagship_loss_and_infinite_replenishment() {
    battle_context::run(|input| {
        let _battle = Battle::new(4);
        battle_context::with(|cx| {
            cx.world.set_activity(IN_ENCOUNTER | IN_BATTLE);

            // Finite NPC fleet: the successor in link order, then none.
            let first = linked_ship(cx, 1, 4, 4);
            let second = linked_ship(cx, 1, 6, 6);
            assert_eq!(next_encounter_ship(cx, input, None, 1), Some(first));
            assert_eq!(next_encounter_ship(cx, input, Some(first), 1), Some(second));
            assert_eq!(next_encounter_ship(cx, input, Some(second), 1), None);

            // Infinite NPC fleet: the dead ship is refilled, renamed with one
            // draw, the side count grows and the head is offered again.
            let fragment = {
                let mut queue = cx.world.npc_built_ships();
                let id = queue
                    .alloc()
                    .unwrap_or_else(|| panic!("fixture fragment allocation"));
                queue.get_mut(id).crew_level = u16::MAX;
                queue.put(id);
                id
            };
            set_crew(cx, second, 0);
            cx.world.random.reseed(29);
            let mut expected = uqm_engine::math::RandomContext::with_seed(29);
            let captain = uqm_engine::world::fleet::captain_name(&mut expected);
            cx.b.counters = [1, 0];
            assert_eq!(next_encounter_ship(cx, input, Some(second), 1), Some(first));
            assert_eq!(cx.b.counters, [1, 1]);
            assert_eq!(cx.world.random.seed(), expected.seed());
            let refilled = cx.pick_ship(second);
            assert_eq!((refilled.crew, refilled.captain), (6, captain));
            let mut fragments = cx.world.npc_built_ships();
            fragments.remove(fragment);
            fragments.free(fragment);

            // The campaign side: a single ship goes straight to the flagship.
            let escort = linked_ship(cx, 0, 3, 3);
            let flagship = linked_ship(cx, 0, 0, 0);
            cx.b.counters = [1, 1];
            assert_eq!(next_encounter_ship(cx, input, None, 0), Some(flagship));

            // No ships left: a dead last ship loses the flagship's crew, a
            // live one retreats at the fuel cost.
            cx.b.counters = [0, 1];
            cx.world.data.flagship.crew_enlisted = 9;
            cx.world.data.flagship.fuel_on_board = 1000;
            set_crew(cx, escort, 0);
            assert_eq!(next_encounter_ship(cx, input, Some(escort), 0), None);
            assert_eq!(cx.world.data.flagship.crew_enlisted, u16::MAX);
            assert_eq!(cx.world.data.flagship.fuel_on_board, 1000);
            cx.world.data.flagship.crew_enlisted = 9;
            set_crew(cx, escort, 3);
            assert_eq!(next_encounter_ship(cx, input, Some(escort), 0), None);
            assert_eq!(cx.world.data.flagship.crew_enlisted, 9);
            println!(
                "U12 retreat fuel 1000 -> {}",
                cx.world.data.flagship.fuel_on_board
            );
            assert!(cx.world.data.flagship.fuel_on_board < 1000);
            cx.world.set_activity(0);
        });
    });
}

fn lifecycle_init_two(_: &mut Cx<'_>) -> i16 {
    LIFECYCLE.with(|calls| calls.borrow_mut().push("init"));
    2
}

fn lifecycle_init_none(_: &mut Cx<'_>) -> i16 {
    LIFECYCLE.with(|calls| calls.borrow_mut().push("init"));
    0
}

fn lifecycle_uninit(cx: &mut Cx<'_>) {
    LIFECYCLE.with(|calls| {
        calls
            .borrow_mut()
            .push(if cx.world.activity() & IN_BATTLE != 0 {
                "uninit in battle"
            } else {
                "uninit"
            })
    });
}

fn run_battle(init: fn(&mut Cx<'_>) -> i16, instant_victory: bool) -> (bool, [u8; 2]) {
    LIFECYCLE.with(|calls| calls.borrow_mut().clear());
    battle_context::with(|cx| {
        cx.kernel
            .install_ship_lifecycle(uqm_engine::battle::services::ShipLifecycle {
                init,
                uninit: lifecycle_uninit,
            });
        cx.kernel.instant_victory = u32::from(instant_victory);
        let mut observer = uqm_engine::observe_port::Unobserved;
        let mut io = uqm_engine::observe::Io {
            observer: &mut observer,
        };
        let result = uqm_modes::battle::battle_native::battle(cx, &mut io, None);
        assert_eq!(cx.kernel.instant_victory, 0);
        assert!(cx.b.net.is_none());
        (result, cx.b.counters)
    })
}

#[test]
fn battle_admission_instant_victory_zero_count_and_a_subsequent_match() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../sc2/content");
    let content = uqm_engine::test_support::native_session::ContentMount::new(&directory);
    content.load_index("uqm.rmp");
    battle_context::run(|_| {
        battle_context::kernel().admit_content(content.content());
        battle_context::with(|cx| cx.world.set_activity(SUPER_MELEE));

        // Instant victory skips the arena after init and reports side 0 alive.
        let (result, counters) = run_battle(lifecycle_init_two, true);
        assert!(!result);
        assert_eq!(counters, [1, 0]);
        assert_eq!(LIFECYCLE.with(|calls| calls.take()), ["init", "uninit"]);
        battle_context::with(|cx| assert_eq!(cx.world.activity() & IN_BATTLE, 0));

        // A subsequent zero-count admission keeps the previous side counts.
        let (result, counters) = run_battle(lifecycle_init_none, false);
        assert!(!result);
        assert_eq!(counters, [1, 0]);
        assert_eq!(LIFECYCLE.with(|calls| calls.take()), ["init", "uninit"]);
        battle_context::with(|cx| {
            assert_eq!(cx.world.activity(), SUPER_MELEE);
            cx.world.set_activity(0);
        });
    });
}

/// Seed a teardown arena: one surviving player ship with `crew` and two
/// floating crew pods; the NPC fleet's first fragment is the survivor's.
fn teardown_arena(cx: &mut Cx<'_>, activity: u16, infinite: bool) -> u16 {
    cx.world.set_activity(activity);
    let fragment = {
        let mut queue = cx.world.npc_built_ships();
        let id = queue
            .alloc()
            .unwrap_or_else(|| panic!("fixture fragment allocation"));
        queue.get_mut(id).crew_level = if infinite { u16::MAX } else { 4 };
        queue.put(id);
        id
    };
    let ship = linked_ship(cx, 1, 4, 10);
    let mut descriptor = uqm_engine::battle::record::RaceDescriptor::EMPTY;
    descriptor.stats.ship_info.crew_level = 3;
    descriptor.stats.ship_info.max_crew = 10;
    cx.attach_descriptor(ship, RaceDesc::fixture(Box::new(descriptor)));
    cx.ship_state_mut(ship).player = 1;
    let element = cx
        .alloc_element()
        .unwrap_or_else(|| panic!("fixture element allocation"));
    cx.element_mut(element).flags = PLAYER_SHIP as u16;
    cx.set_parent(element, Some(ship));
    cx.set_ship_element(ship, Some(element));
    cx.put(element);
    for _ in 0..2 {
        let pod = cx
            .alloc_element()
            .unwrap_or_else(|| panic!("fixture element allocation"));
        cx.element_mut(pod).flags = CREW_OBJECT as u16;
        cx.put(pod);
    }
    uqm_rust::game_init::space_resources::uninit_ships(cx);
    let crew = cx.world.npc_built_ships_ref().get(fragment).crew_level;
    let mut queue = cx.world.npc_built_ships();
    queue.remove(fragment);
    queue.free(fragment);
    crew
}

#[test]
fn encounter_teardown_recovers_floating_crew_and_writes_back_only_finite_unaborted_fleets() {
    battle_context::run(|_| {
        for (activity, infinite, expected) in [
            (IN_ENCOUNTER | IN_BATTLE, false, 5),
            (IN_ENCOUNTER | IN_BATTLE | CHECK_ABORT, false, 4),
            (IN_ENCOUNTER | IN_BATTLE, true, u16::MAX),
        ] {
            let _battle = Battle::new(8);
            let crew = battle_context::with(|cx| {
                let crew = teardown_arena(cx, activity, infinite);
                assert_eq!(cx.world.activity(), activity & !IN_BATTLE);
                cx.world.set_activity(0);
                let mut next = cx.elements().head();
                while let Some(id) = next {
                    next = cx.elements().succ(id);
                    uqm_modes::battle::sounds::engine::unlink(cx, id);
                    cx.dispose(id);
                }
                for side in 0..2 {
                    cx.reset_ships(side);
                }
                crew
            });
            println!("U12 teardown activity={activity:#x} infinite={infinite} crew={crew}");
            assert_eq!(crew, expected);
        }
    });
}
