//! Species content on the shipped content tree: definitions, the melee catalog,
//! campaign slot aliases, descriptor variants, missing assets, spawn failure and
//! the order in which a descriptor releases what it loaded.
#![forbid(unsafe_code)]

use std::borrow::Cow;
use std::path::Path;
use uqm_content::ships::catalog::{self, CatalogError, CatalogIndex};
use uqm_engine::battle::record::RaceDescriptor;
use uqm_engine::battle::{Battle, Cx, RaceDesc};
use uqm_engine::collections::observation::{Event, Sink};
use uqm_engine::graphics::{context::LoadedContext, drawable::LoadedDrawable};
use uqm_engine::species::species_id::{
    SPECIES_ID_ARILOU_ID, SPECIES_ID_CHMMR_ID, SPECIES_ID_EARTHLING_ID, SPECIES_ID_NO_ID,
    SPECIES_ID_NUM_SPECIES_ID, SPECIES_ID_ORZ_ID, SPECIES_ID_PKUNK_ID, SPECIES_ID_SHOFIXTI_ID,
    SPECIES_ID_SIS_SHIP_ID,
};
use uqm_engine::species::{conv, ship, Species};
use uqm_engine::strings::owned_table::LoadedTextTable;
use uqm_engine::test_support::native_session::{remove_resource, ContentMount, FixtureFiles};
use uqm_engine::world::activity::{activity_kinds, ActivityKind};
use uqm_engine::{Game, StoryKey, World};

fn shipped() -> ContentMount {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sc2/content");
    let mount = ContentMount::new(&directory);
    mount.load_index("uqm.rmp");
    mount
}

fn game(mount: &ContentMount) -> Game {
    let mut game = Game::new();
    game.kernel.admit_content(mount.content());
    game
}

fn load(game: &mut Game, species: u32, battle: bool) -> Option<RaceDesc> {
    let species = Species::from_id(species)?;
    let content = game.kernel.content();
    uqm_content::ships::load_descriptor(
        &game.kernel.renderer,
        &content,
        game.kernel.trace(),
        &mut game.world,
        species,
        battle,
    )
}

fn name(descriptor: &RaceDesc) -> String {
    String::from_utf8_lossy(descriptor.label(2).0.to_bytes()).into_owned()
}

/// Drawable allocations and releases `trace` recorded since its last drain.
fn drawables(trace: &Sink) -> (Vec<usize>, Vec<usize>) {
    let mut loaded = Vec::new();
    let mut freed = Vec::new();
    for event in trace.drain() {
        match event {
            Event::Drawable(address) => loaded.push(address),
            Event::DrawableFree(address) => freed.push(address),
            _ => {}
        }
    }
    (loaded, freed)
}

/// Each released drawable as its allocation position, or `?` for a foreign one.
fn release_positions(loaded: &[usize], freed: &[usize]) -> Vec<String> {
    freed
        .iter()
        .map(|address| {
            loaded
                .iter()
                .position(|candidate| candidate == address)
                .map_or_else(|| "?".to_owned(), |position| position.to_string())
        })
        .collect()
}

fn definition(species: u32, descriptor: &RaceDesc) -> String {
    let info = *descriptor.info();
    format!(
        "{species} {:?} cost={} crew={}/{} energy={}/{} icons={} melee={} strings={} race={}",
        name(descriptor),
        info.ship_cost,
        info.crew_level,
        info.max_crew,
        info.energy_level,
        info.max_energy,
        !info.icons.is_null(),
        !info.melee_icon.is_null(),
        info.race_strings.is_some(),
        descriptor.race().is_some(),
    )
}

fn variant(descriptor: &RaceDescriptor) -> String {
    let c = descriptor.stats.characteristics;
    let r = descriptor.resources;
    format!(
        "thrust={}/{} waits={}/{}/{}/{}/{} costs={}/{} regen={} mass={} crew={}/{} flags={:#x} \
         ship={:?} special={:?} captain={:?} callbacks={:?}",
        c.max_thrust,
        c.thrust_increment,
        c.turn_wait,
        c.thrust_wait,
        c.weapon_wait,
        c.special_wait,
        c.energy_wait,
        c.weapon_energy_cost,
        c.special_energy_cost,
        c.energy_regeneration,
        c.ship_mass,
        descriptor.stats.ship_info.crew_level,
        descriptor.stats.ship_info.max_crew,
        descriptor.stats.ship_info.ship_flags,
        r.ship[0],
        r.special[0],
        r.captain,
        descriptor.callbacks().map(|callback| callback != 0),
    )
}

/// Load a metadata descriptor, read its variant and release it through its owner.
fn loaded_variant(game: &mut Game, species: u32) -> String {
    let descriptor = load(game, species, false)
        .unwrap_or_else(|| panic!("species {species} has no metadata descriptor"));
    let raw = descriptor.into_legacy();
    let observed = variant(&raw);
    RaceDesc::fixture(Box::new(raw)).unload(&mut game.world, game.kernel.trace(), false);
    observed
}

#[test]
#[serial_test::serial]
fn every_species_definition_loads_navigation_metadata_and_no_other_id_is_a_species() {
    let mount = shipped();
    let mut game = game(&mount);
    let mut observed = Vec::new();
    for species in SPECIES_ID_NO_ID..=SPECIES_ID_NUM_SPECIES_ID {
        match load(&mut game, species, false) {
            Some(descriptor) => {
                observed.push(definition(species, &descriptor));
                descriptor.unload(&mut game.world, game.kernel.trace(), false);
            }
            None => observed.push(format!("{species} absent")),
        }
    }
    assert_eq!(observed, DEFINITIONS);
}

#[test]
#[serial_test::serial]
fn melee_catalog_holds_25_species_sorted_by_loaded_name_bytes_and_rejects_an_unnamed_entry() {
    let mount = shipped();
    let mut game = game(&mount);
    for &species in Species::melee() {
        catalog::load_entry(&mut game.world, &mut game.kernel, species).unwrap();
    }
    let order: Vec<String> = catalog::snapshot(&game.kernel)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let descriptor =
                catalog::descriptor_in(&game.kernel, CatalogIndex::new(index as u16)).unwrap();
            let name = String::from_utf8_lossy(descriptor.catalog_name().unwrap()).into_owned();
            format!("{index} {} {name:?}", entry.species.id())
        })
        .collect();
    assert_eq!(order, MELEE_ORDER);
    let lookups: Vec<i32> = (SPECIES_ID_NO_ID..=SPECIES_ID_NUM_SPECIES_ID)
        .map(|species| {
            Species::from_id(species)
                .and_then(|species| catalog::find(&game.kernel.master_queue, species))
                .map_or(-1, |index| i32::from(index.get()))
        })
        .collect();
    assert_eq!(
        lookups,
        [
            -1, 1, 3, 5, 11, 12, 13, 15, 16, 18, 21, 22, 23, 8, 4, 6, 10, 14, 19, 20, 24, 17, 7, 0,
            2, 9, -1, -1, -1, -1
        ]
    );
    let choices = catalog::choices(&game.kernel.renderer, &game.kernel.master_queue);
    assert_eq!(choices.len(), 25);
    assert!(choices
        .iter()
        .all(|choice| !choice.icon.is_absent() && !choice.melee_icon.is_absent()));
    // A definition without a loaded name is rejected, and the descriptor it
    // loaded is released through its owner.
    let trace = game.kernel.ensure_trace().clone();
    trace.drain();
    assert_eq!(
        catalog::load_entry(&mut game.world, &mut game.kernel, Species::SisShip),
        Err(CatalogError::Unnamed(Species::SisShip))
    );
    let (mut loaded, mut freed) = drawables(&trace);
    assert!(!loaded.is_empty(), "the flagship icons loaded");
    loaded.sort_unstable();
    freed.sort_unstable();
    assert_eq!(
        freed, loaded,
        "the rejected descriptor released what it loaded"
    );
    assert_eq!(game.kernel.master_queue.count(), 25);
    catalog::free(&mut game.world, &mut game.kernel);
    assert_eq!(game.kernel.master_queue.count(), 0);
}

#[test]
#[serial_test::serial]
fn equal_loaded_names_keep_their_insertion_order_after_all_equal_entries() {
    let files = FixtureFiles::new();
    let mut index = String::new();
    for (key, name) in [
        ("arilou", "Zulu"),
        ("chmmr", "Echo"),
        ("earthling", "Alpha"),
        ("orz", "Echo"),
        ("pkunk", "Echo"),
    ] {
        files.write(
            &format!("{key}.txt"),
            &format!("#(ship)\n{key}\n#(captain)\nCaptain\n#(race)\n{name}\n"),
        );
        index.push_str(&format!("ship.{key}.text = STRTAB:{key}.txt\n"));
    }
    files.write("ships.rmp", &index);
    let mount = ContentMount::new(files.path());
    let mut world = World::new();
    let mut kernel = uqm_engine::Kernel::new();
    kernel.admit_content(mount.load_index("ships.rmp"));
    for species in [
        Species::Arilou,
        Species::Chmmr,
        Species::Earthling,
        Species::Orz,
        Species::Pkunk,
    ] {
        catalog::load_entry(&mut world, &mut kernel, species).unwrap();
    }
    let order: Vec<_> = catalog::snapshot(&kernel)
        .iter()
        .map(|entry| entry.species.id())
        .collect();
    assert_eq!(
        order,
        [
            SPECIES_ID_EARTHLING_ID,
            SPECIES_ID_CHMMR_ID,
            SPECIES_ID_ORZ_ID,
            SPECIES_ID_PKUNK_ID,
            SPECIES_ID_ARILOU_ID,
        ]
    );
    for (index, expected) in [b"Alpha".as_slice(), b"Echo", b"Echo", b"Echo", b"Zulu"]
        .into_iter()
        .enumerate()
    {
        let descriptor = catalog::descriptor_in(&kernel, CatalogIndex::new(index as u16)).unwrap();
        assert_eq!(descriptor.catalog_name(), Some(expected));
    }
    catalog::free(&mut world, &mut kernel);
}

#[test]
#[serial_test::serial]
fn campaign_fleet_slots_alias_species_rebels_and_the_probe() {
    assert_eq!(ship::SAMATRA_SHIP, ship::URQUAN_DRONE_SHIP);
    assert_eq!(
        [ship::YEHAT_REBEL_SHIP, ship::URQUAN_DRONE_SHIP],
        [22, 23],
        "campaign slots"
    );
    assert_eq!(
        [conv::YEHAT_REBEL, conv::URQUAN_DRONE, conv::COMMANDER],
        [25, 24, 2],
        "conversation identities"
    );
    let mount = shipped();
    let mut game = game(&mount);
    let renderer = game.kernel.renderer.clone();
    let screen = LoadedDrawable::create(&renderer, 8, 320, 240, 1).unwrap();
    let status = LoadedContext::create(&renderer, c"ship content status");
    let space = LoadedContext::create(&renderer, c"ship content space");
    game.kernel.screen = screen.first_frame();
    game.kernel.status_context = Some(status.context());
    game.kernel.space_context = Some(space.context());
    game.kernel.install_game_text(LoadedTextTable::fixture(vec![
        b"Name\0".to_vec();
        uqm_modes::starbase::ids::NAMING_STRING_BASE
            as usize
            + 4
    ]));
    game.world
        .set_catalog(Cow::Borrowed(&uqm_modes::planets::tables::STARMAP_ARRAY));
    for &species in Species::melee() {
        catalog::load_entry(&mut game.world, &mut game.kernel, species).unwrap();
    }
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    uqm_modes::navigation::globals::init_game_structures(&mut cx).unwrap();
    let slots: Vec<String> = {
        let fleets = cx.world.avail_races_ref();
        (0..fleets.count())
            .map(|slot| {
                let fleet = fleets.record(fleets.at(slot).unwrap());
                format!(
                    "{slot} species={} crew={}/{} strength={} icons={} strings={}",
                    fleet.species_id,
                    fleet.crew_level,
                    fleet.max_crew,
                    fleet.actual_strength,
                    !fleet.icons.is_null(),
                    fleet.race_strings.is_some(),
                )
            })
            .collect()
    };
    assert_eq!(slots, FLEET_SLOTS);
    uqm_modes::navigation::globals::uninit_game_structures(&mut cx);
    cx.world.release_campaign_probe();
    cx.kernel.release_navigation_graphics();
    catalog::free(cx.world, cx.kernel);
}

#[test]
#[serial_test::serial]
fn flagship_and_scout_descriptors_are_mutated_by_campaign_state() {
    const FUSION_THRUSTER: u8 = 1;
    const TURNING_JETS: u8 = 2;
    const CREW_POD: u8 = 3;
    const GUN_WEAPON: u8 = 9;
    let mount = shipped();
    let mut game = game(&mount);
    uqm_engine::state::ffi::rust_init_game_state(&mut game.world);
    let flagship = &mut game.world.data.flagship;
    flagship.module_slots = [255; 16];
    flagship.module_slots[0] = CREW_POD;
    flagship.module_slots[15] = GUN_WEAPON;
    flagship.drive_slots = [255; 11];
    flagship.drive_slots[..2].fill(FUSION_THRUSTER);
    flagship.jet_slots = [255; 8];
    flagship.jet_slots[0] = TURNING_JETS;
    flagship.crew_enlisted = 10;
    let mut observed = Vec::new();
    for (label, activity) in [
        ("interplanetary", ActivityKind::InInterplanetary as u16),
        ("hyperspace", ActivityKind::InHyperspace as u16),
        ("melee", activity_kinds::SUPER_MELEE),
    ] {
        game.world.set_activity(activity);
        let line = loaded_variant(&mut game, SPECIES_ID_SIS_SHIP_ID);
        observed.push(format!("flagship {label} {line}"));
    }
    for (label, activity, recruited) in [
        ("melee", activity_kinds::SUPER_MELEE, 0),
        ("encounter", activity_kinds::IN_ENCOUNTER, 0),
        ("recruited", activity_kinds::IN_ENCOUNTER, 1),
    ] {
        game.world.set_activity(activity);
        game.world
            .set_story_state(StoryKey::SHOFIXTI_RECRUITED, recruited);
        let line = loaded_variant(&mut game, SPECIES_ID_SHOFIXTI_ID);
        observed.push(format!("scout {label} {line}"));
    }
    assert_eq!(observed, VARIANTS);
}

#[test]
#[serial_test::serial]
fn battle_descriptor_releases_every_loaded_drawable_in_a_fixed_order() {
    let mount = shipped();
    let mut game = game(&mount);
    let trace = game.kernel.ensure_trace().clone();
    trace.drain();
    let descriptor = load(&mut game, SPECIES_ID_ORZ_ID, true).unwrap();
    let (loaded, freed) = drawables(&trace);
    assert!(freed.is_empty(), "loading released {freed:?}");
    descriptor.unload(&mut game.world, &trace, true);
    let (reloaded, freed) = drawables(&trace);
    assert!(reloaded.is_empty());
    // Icons, melee icon, ship, weapon and special views, then the captain.
    assert_eq!(loaded.len(), 12, "battle drawables");
    // Special, weapon and ship views, the captain, the melee icon, then icons.
    assert_eq!(
        release_positions(&loaded, &freed),
        ["8", "9", "10", "5", "6", "7", "2", "3", "4", "11", "1", "0"],
        "release order"
    );
}

#[test]
#[serial_test::serial]
fn missing_assets_separate_optional_navigation_art_from_required_battle_art() {
    let mount = shipped();
    let mut game = game(&mount);
    let trace = game.kernel.ensure_trace().clone();
    let mut observed = Vec::new();
    for key in [
        "ship.orz.icons",
        "ship.orz.meleeicons",
        "ship.orz.text",
        "ship.orz.graphics.nemesis.small",
        "ship.orz.graphics.howitzer.large",
        "ship.orz.graphics.turret.medium",
        "ship.orz.graphics.captain",
        "ship.orz.ditty",
        "ship.orz.sounds",
    ] {
        game.kernel.admit_content(mount.content());
        remove_resource(&mut game.kernel, key);
        let metadata = load(&mut game, SPECIES_ID_ORZ_ID, false).map(|descriptor| {
            let line = definition(SPECIES_ID_ORZ_ID, &descriptor);
            descriptor.unload(&mut game.world, &trace, false);
            line
        });
        trace.drain();
        let battle = load(&mut game, SPECIES_ID_ORZ_ID, true);
        let admitted = battle.is_some();
        if let Some(descriptor) = battle {
            descriptor.unload(&mut game.world, &trace, true);
        }
        let (loaded, freed) = drawables(&trace);
        let mut leaked = loaded.clone();
        leaked.retain(|address| !freed.contains(address));
        observed.push(format!(
            "{key}: metadata={metadata:?} battle={admitted} loaded={} leaked={}",
            loaded.len(),
            leaked.len()
        ));
    }
    assert_eq!(observed, MISSING_ASSETS);
}

#[test]
#[serial_test::serial]
fn spawn_without_an_element_slot_leaves_the_battle_descriptor_on_its_ship() {
    let mount = shipped();
    let mut game = game(&mount);
    game.kernel.reset_element_capacity(0);
    game.kernel.reset_ship_capacity(0, 1);
    let ship = {
        let mut ships = game.kernel.ships(0);
        let link = ships.build(SPECIES_ID_ORZ_ID).unwrap();
        ships.ship_id(link)
    };
    let trace = game.kernel.ensure_trace().clone();
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    trace.drain();
    assert_eq!(uqm_modes::battle::ship_native::spawn_ship(&mut cx, ship), 0);
    let (loaded, freed) = drawables(&trace);
    assert!(freed.is_empty(), "failed spawn released {freed:?}");
    assert!(cx.optional_ship_element(ship).is_none());
    assert!(
        cx.ship(ship).descriptor.is_some(),
        "the failed spawn keeps its descriptor on the ship"
    );
    assert_eq!(cx.race_stats(ship).ship_info.crew_level, 16);
    let descriptor = cx.take_descriptor(ship).unwrap();
    descriptor.unload(cx.world, &trace, true);
    let (_, freed) = drawables(&trace);
    let mut released = freed.clone();
    released.sort_unstable();
    let mut acquired = loaded.clone();
    acquired.sort_unstable();
    assert_eq!(released, acquired, "every loaded drawable is released once");
}

/// Parent observation on the shipped content: the probe has no icons or
/// strings, and the flagship, Sa-Matra and probe have no loaded name.
const DEFINITIONS: [&str; 30] = [
    "0 absent",
    "1 \"Arilou\" cost=16 crew=6/6 energy=20/20 icons=true melee=true strings=true race=true",
    "2 \"Chmmr\" cost=30 crew=42/42 energy=42/42 icons=true melee=true strings=true race=true",
    "3 \"Earth.\" cost=11 crew=18/18 energy=18/18 icons=true melee=true strings=true race=true",
    "4 \"Orz\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true",
    "5 \"Pkunk\" cost=20 crew=8/8 energy=12/12 icons=true melee=true strings=true race=true",
    "6 \"Shofix.\" cost=5 crew=6/6 energy=4/4 icons=true melee=true strings=true race=true",
    "7 \"Spathi\" cost=18 crew=30/30 energy=10/10 icons=true melee=true strings=true race=true",
    "8 \"Supox\" cost=16 crew=12/12 energy=16/16 icons=true melee=true strings=true race=true",
    "9 \"Thradd.\" cost=10 crew=8/8 energy=24/24 icons=true melee=true strings=true race=true",
    "10 \"Utwig\" cost=22 crew=20/20 energy=10/20 icons=true melee=true strings=true race=true",
    "11 \"VUX\" cost=12 crew=20/20 energy=40/40 icons=true melee=true strings=true race=true",
    "12 \"Yehat\" cost=23 crew=20/20 energy=10/10 icons=true melee=true strings=true race=true",
    "13 \"Melnorme\" cost=18 crew=20/20 energy=42/42 icons=true melee=true strings=true race=true",
    "14 \"Druuge\" cost=17 crew=14/14 energy=32/32 icons=true melee=true strings=true race=true",
    "15 \"Ilwrath\" cost=10 crew=22/22 energy=16/16 icons=true melee=true strings=true race=true",
    "16 \"Mycon\" cost=21 crew=20/20 energy=40/40 icons=true melee=true strings=true race=true",
    "17 \"Slylan.\" cost=17 crew=12/12 energy=20/20 icons=true melee=true strings=true race=true",
    "18 \"Umgah\" cost=7 crew=10/10 energy=30/30 icons=true melee=true strings=true race=true",
    "19 \"Ur-Quan\" cost=30 crew=42/42 energy=42/42 icons=true melee=true strings=true race=true",
    "20 \"ZoqFot\" cost=6 crew=10/10 energy=10/10 icons=true melee=true strings=true race=true",
    "21 \"Syreen\" cost=13 crew=12/42 energy=16/16 icons=true melee=true strings=true race=true",
    "22 \"Kohr-Ah\" cost=30 crew=42/42 energy=42/42 icons=true melee=true strings=true race=true",
    "23 \"Andro.\" cost=15 crew=20/20 energy=24/24 icons=true melee=true strings=true race=true",
    "24 \"Chenje.\" cost=28 crew=36/36 energy=30/30 icons=true melee=true strings=true race=true",
    "25 \"Mmrn.\" cost=19 crew=20/20 energy=10/10 icons=true melee=true strings=true race=true",
    "26 \"\" cost=16 crew=0/0 energy=42/42 icons=true melee=false strings=false race=true",
    "27 \"\" cost=16 crew=1/1 energy=42/42 icons=false melee=false strings=false race=true",
    "28 \"\" cost=0 crew=1/1 energy=1/1 icons=false melee=true strings=false race=true",
    "29 absent",
];

/// Loaded-name order is byte order: `VUX` sorts before `Yehat`.
const MELEE_ORDER: [&str; 25] = [
    "0 23 \"Andro.\"",
    "1 1 \"Arilou\"",
    "2 24 \"Chenje.\"",
    "3 2 \"Chmmr\"",
    "4 14 \"Druuge\"",
    "5 3 \"Earth.\"",
    "6 15 \"Ilwrath\"",
    "7 22 \"Kohr-Ah\"",
    "8 13 \"Melnorme\"",
    "9 25 \"Mmrn.\"",
    "10 16 \"Mycon\"",
    "11 4 \"Orz\"",
    "12 5 \"Pkunk\"",
    "13 6 \"Shofix.\"",
    "14 17 \"Slylan.\"",
    "15 7 \"Spathi\"",
    "16 8 \"Supox\"",
    "17 21 \"Syreen\"",
    "18 9 \"Thradd.\"",
    "19 18 \"Umgah\"",
    "20 19 \"Ur-Quan\"",
    "21 10 \"Utwig\"",
    "22 11 \"VUX\"",
    "23 12 \"Yehat\"",
    "24 20 \"ZoqFot\"",
];

/// Slot 22 is the rebel Yehat (species 12, no strength) and slot 23 the probe.
const FLEET_SLOTS: [&str; 24] = [
    "0 species=1 crew=6/6 strength=44 icons=true strings=true",
    "1 species=2 crew=42/42 strength=0 icons=true strings=true",
    "2 species=3 crew=18/18 strength=0 icons=true strings=true",
    "3 species=4 crew=16/16 strength=60 icons=true strings=true",
    "4 species=5 crew=8/8 strength=120 icons=true strings=true",
    "5 species=6 crew=6/6 strength=0 icons=true strings=true",
    "6 species=7 crew=30/30 strength=180 icons=true strings=true",
    "7 species=8 crew=12/12 strength=60 icons=true strings=true",
    "8 species=9 crew=8/8 strength=150 icons=true strings=true",
    "9 species=10 crew=20/20 strength=120 icons=true strings=true",
    "10 species=11 crew=20/20 strength=162 icons=true strings=true",
    "11 species=12 crew=20/20 strength=136 icons=true strings=true",
    "12 species=13 crew=20/20 strength=65535 icons=true strings=true",
    "13 species=14 crew=14/14 strength=254 icons=true strings=true",
    "14 species=15 crew=22/22 strength=256 icons=true strings=true",
    "15 species=16 crew=20/20 strength=194 icons=true strings=true",
    "16 species=17 crew=12/12 strength=65535 icons=true strings=true",
    "17 species=18 crew=10/10 strength=150 icons=true strings=true",
    "18 species=19 crew=42/42 strength=484 icons=true strings=true",
    "19 species=20 crew=10/10 strength=58 icons=true strings=true",
    "20 species=21 crew=12/42 strength=0 icons=true strings=true",
    "21 species=22 crew=42/42 strength=484 icons=true strings=true",
    "22 species=12 crew=20/20 strength=0 icons=true strings=true",
    "23 species=28 crew=1/1 strength=0 icons=false strings=false",
];

/// Modules, hyperspace and melee change the flagship; an unrecruited
/// Shofixti in an encounter is the old scout without its special.
const VARIANTS: [&str; 6] = [
    "flagship interplanetary thrust=16/4 waits=15/5/6/9/10 costs=3/0 regen=1 mass=10 crew=11/51 flags=0x2080 ship=Some(\"ship.flagship.graphics.flagship.large\") special=None captain=Some(\"ship.flagship.graphics.captain\") callbacks=[true, true, true, true, true]",
    "flagship hyperspace thrust=12/4 waits=15/5/6/9/10 costs=3/0 regen=1 mass=10 crew=11/51 flags=0x2080 ship=Some(\"ship.flagship.graphics.hyperspace\") special=None captain=None callbacks=[true, true, true, false, false]",
    "flagship melee thrust=16/4 waits=15/5/6/9/10 costs=3/0 regen=1 mass=10 crew=50/50 flags=0x80 ship=Some(\"ship.flagship.graphics.flagship.large\") special=None captain=Some(\"ship.flagship.graphics.captain\") callbacks=[true, true, true, true, true]",
    "scout melee thrust=35/5 waits=1/0/3/0/9 costs=1/0 regen=1 mass=1 crew=6/6 flags=0x80 ship=Some(\"ship.shofixti.graphics.scout.large\") special=Some(\"ship.shofixti.graphics.destruct.large\") captain=Some(\"ship.shofixti.graphics.captain\") callbacks=[false, false, true, true, true]",
    "scout encounter thrust=8/4 waits=4/3/10/0/9 costs=1/0 regen=1 mass=1 crew=6/6 flags=0x80 ship=Some(\"ship.shofixti.graphics.oldscout.large\") special=None captain=Some(\"ship.shofixti.graphics.oldcaptain\") callbacks=[false, false, true, true, true]",
    "scout recruited thrust=35/5 waits=1/0/3/0/9 costs=1/0 regen=1 mass=1 crew=6/6 flags=0x80 ship=Some(\"ship.shofixti.graphics.scout.large\") special=Some(\"ship.shofixti.graphics.destruct.large\") captain=Some(\"ship.shofixti.graphics.captain\") callbacks=[false, false, true, true, true]",
];

/// Icons, melee icon and text are optional even for battle, so a battle
/// descriptor without text has no name; every combat asset is required and a
/// failed load releases what it acquired.
const MISSING_ASSETS: [&str; 9] = [
    "ship.orz.icons: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=false melee=true strings=true race=true\") battle=true loaded=11 leaked=0",
    "ship.orz.meleeicons: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=false strings=true race=true\") battle=true loaded=11 leaked=0",
    "ship.orz.text: metadata=Some(\"4 \\\"\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=false race=true\") battle=true loaded=12 leaked=0",
    "ship.orz.graphics.nemesis.small: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true\") battle=false loaded=4 leaked=0",
    "ship.orz.graphics.howitzer.large: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true\") battle=false loaded=5 leaked=0",
    "ship.orz.graphics.turret.medium: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true\") battle=false loaded=9 leaked=0",
    "ship.orz.graphics.captain: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true\") battle=false loaded=11 leaked=0",
    "ship.orz.ditty: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true\") battle=false loaded=12 leaked=0",
    "ship.orz.sounds: metadata=Some(\"4 \\\"Orz\\\" cost=23 crew=16/16 energy=20/20 icons=true melee=true strings=true race=true\") battle=false loaded=12 leaked=0",
];
