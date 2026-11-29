//! Species content on the shipped content tree: definitions, the melee catalog,
//! campaign slot aliases, descriptor variants, missing assets, spawn failure and
//! the order in which a descriptor releases what it loaded.
#![forbid(unsafe_code)]

use std::borrow::Cow;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use uqm_content::ships::master_native::{self, engine};
use uqm_content::ships::DescriptorLoader;
use uqm_engine::battle::record::RaceDescriptor;
use uqm_engine::battle::{Battle, Cx, RaceDesc};
use uqm_engine::collections::observation::{self, Event};
use uqm_engine::graphics::{context::LoadedContext, drawable::LoadedDrawable};
use uqm_engine::species::species_id::{
    SPECIES_ID_ARILOU_ID, SPECIES_ID_CHMMR_ID, SPECIES_ID_EARTHLING_ID, SPECIES_ID_LAST_MELEE_ID,
    SPECIES_ID_NO_ID, SPECIES_ID_NUM_SPECIES_ID, SPECIES_ID_ORZ_ID, SPECIES_ID_PKUNK_ID,
    SPECIES_ID_SHOFIXTI_ID, SPECIES_ID_SIS_SHIP_ID,
};
use uqm_engine::species::{conv, ship};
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
    let content = game.kernel.content();
    RaceDesc::load(&content, &mut game.world, species, battle)
}

fn name(descriptor: &RaceDesc) -> String {
    String::from_utf8_lossy(descriptor.label(2).0.to_bytes()).into_owned()
}

/// Drawable allocations and releases recorded since the last drain.
fn drawables() -> (Vec<usize>, Vec<usize>) {
    let mut loaded = Vec::new();
    let mut freed = Vec::new();
    for event in observation::drain() {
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
    let c = descriptor.characteristics;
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
        descriptor.ship_info.crew_level,
        descriptor.ship_info.max_crew,
        descriptor.ship_info.ship_flags,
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
    RaceDesc::fixture(Box::new(raw)).unload(&mut game.world, false);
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
                descriptor.unload(&mut game.world, false);
            }
            None => observed.push(format!("{species} absent")),
        }
    }
    assert_eq!(observed, Vec::<String>::new());
}

#[test]
#[serial_test::serial]
fn melee_catalog_holds_25_species_sorted_by_loaded_name_bytes_and_rejects_a_26th() {
    let mount = shipped();
    let mut game = game(&mount);
    for species in SPECIES_ID_ARILOU_ID..=SPECIES_ID_LAST_MELEE_ID {
        engine::load_entry(&mut game.world, &mut game.kernel, species);
    }
    let order: Vec<String> = engine::snapshot(&game.kernel)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let descriptor = engine::descriptor_in(&game.kernel, index as u16).unwrap();
            let name = String::from_utf8_lossy(descriptor.catalog_name()).into_owned();
            format!("{index} {} {name:?}", entry.species)
        })
        .collect();
    assert_eq!(order, Vec::<String>::new());
    let lookups: Vec<(u32, i32)> = (SPECIES_ID_NO_ID..=SPECIES_ID_NUM_SPECIES_ID)
        .map(|species| {
            (
                species,
                master_native::find(&game.kernel.master_queue, species),
            )
        })
        .collect();
    assert_eq!(lookups, Vec::<(u32, i32)>::new());
    let choices = master_native::choices(&game.kernel.master_queue);
    assert_eq!(choices.len(), 25);
    assert!(choices
        .iter()
        .all(|choice| !choice.icon.is_absent() && !choice.melee_icon.is_absent()));
    let full = catch_unwind(AssertUnwindSafe(|| {
        engine::load_entry(&mut game.world, &mut game.kernel, SPECIES_ID_SIS_SHIP_ID)
    }));
    assert!(full.is_ok(), "a 26th catalog entry panics");
    assert_eq!(game.kernel.master_queue.count(), 25);
    engine::free(&mut game.world, &mut game.kernel);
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
        SPECIES_ID_ARILOU_ID,
        SPECIES_ID_CHMMR_ID,
        SPECIES_ID_EARTHLING_ID,
        SPECIES_ID_ORZ_ID,
        SPECIES_ID_PKUNK_ID,
    ] {
        engine::load_entry(&mut world, &mut kernel, species);
    }
    let order: Vec<_> = engine::snapshot(&kernel)
        .iter()
        .map(|entry| entry.species)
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
        let descriptor = engine::descriptor_in(&kernel, index as u16).unwrap();
        assert_eq!(descriptor.catalog_name(), expected);
    }
    engine::free(&mut world, &mut kernel);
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
    let screen = LoadedDrawable::create(8, 320, 240, 1).unwrap();
    let status = LoadedContext::create(c"ship content status");
    let space = LoadedContext::create(c"ship content space");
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
    for species in SPECIES_ID_ARILOU_ID..=SPECIES_ID_LAST_MELEE_ID {
        engine::load_entry(&mut game.world, &mut game.kernel, species);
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
    assert_eq!(slots, Vec::<String>::new());
    uqm_modes::navigation::globals::uninit_game_structures(&mut cx);
    cx.world.release_campaign_probe();
    cx.kernel.release_navigation_graphics();
    engine::free(cx.world, cx.kernel);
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
    assert_eq!(observed, Vec::<String>::new());
}

#[test]
#[serial_test::serial]
fn battle_descriptor_releases_every_loaded_drawable_in_a_fixed_order() {
    let mount = shipped();
    let mut game = game(&mount);
    observation::enable();
    observation::drain();
    let descriptor = load(&mut game, SPECIES_ID_ORZ_ID, true).unwrap();
    let (loaded, freed) = drawables();
    assert!(freed.is_empty(), "loading released {freed:?}");
    descriptor.unload(&mut game.world, true);
    let (reloaded, freed) = drawables();
    assert!(reloaded.is_empty());
    assert_eq!(loaded.len(), 0, "battle drawables");
    assert_eq!(
        release_positions(&loaded, &freed),
        Vec::<String>::new(),
        "release order"
    );
}

#[test]
#[serial_test::serial]
fn missing_assets_separate_optional_navigation_art_from_required_battle_art() {
    let mount = shipped();
    let mut game = game(&mount);
    observation::enable();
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
            descriptor.unload(&mut game.world, false);
            line
        });
        observation::drain();
        let battle = load(&mut game, SPECIES_ID_ORZ_ID, true);
        let admitted = battle.is_some();
        if let Some(descriptor) = battle {
            descriptor.unload(&mut game.world, true);
        }
        let (loaded, freed) = drawables();
        let mut leaked = loaded.clone();
        leaked.retain(|address| !freed.contains(address));
        observed.push(format!(
            "{key}: metadata={metadata:?} battle={admitted} loaded={} leaked={}",
            loaded.len(),
            leaked.len()
        ));
    }
    assert_eq!(observed, Vec::<String>::new());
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
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    observation::enable();
    observation::drain();
    assert_eq!(uqm_modes::battle::ship_native::spawn_ship(&mut cx, ship), 0);
    let (loaded, freed) = drawables();
    assert!(freed.is_empty(), "failed spawn released {freed:?}");
    assert!(cx.optional_ship_element(ship).is_none());
    assert!(
        cx.ship(ship).descriptor.is_some(),
        "the failed spawn keeps its descriptor on the ship"
    );
    assert_eq!(cx.race_stats(ship).ship_info.crew_level, 16);
    let descriptor = cx.take_descriptor(ship).unwrap();
    descriptor.unload(cx.world, true);
    let (_, freed) = drawables();
    let mut released = freed.clone();
    released.sort_unstable();
    let mut acquired = loaded.clone();
    acquired.sort_unstable();
    assert_eq!(released, acquired, "every loaded drawable is released once");
}
