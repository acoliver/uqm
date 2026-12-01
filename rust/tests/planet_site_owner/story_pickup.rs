use super::registered::visit;
use super::*;
use uqm_engine::world::{
    generation::Body,
    planet_info::{PlanetInfoManager, ScanRetrieveMask},
    state_file::STARINFO_FILE,
};
use uqm_modes::planet_side::{
    generation::{PickupDisposition, ScanNodeId, ScanType, SurfaceGenerator},
    generation_adapter::CffiSurfaceGenerator,
    special_effects::{PickupContext, SpecialPickupEffects},
};

fn pickup(
    game: &mut Game,
    index: u8,
    body: Body,
    scan: ScanType,
) -> (PickupDisposition, SpecialPickupEffects) {
    let context = uqm_engine::graphics::context::LoadedContext::create(
        &game.kernel.renderer,
        c"registered pickup",
    );
    let mut result = None;
    visit(game, index, |cx, io, solar| {
        solar.sys.sun.num_planets = 9;
        for planet in &mut solar.sys.planets {
            planet.num_planets = 4;
        }
        let planet = match body {
            Body::Planet(planet) | Body::Moon { planet, .. } => planet,
        };
        solar.enter_inner(planet);
        solar.enter_orbit(body);
        let (star, planet, moon) = solar.selected_location().persistence_key();
        let key = (usize::from(star), usize::from(planet), usize::from(moon));
        let moons = [4; 9];
        if cx.world.files.contents(STARINFO_FILE).is_empty() {
            PlanetInfoManager::new(&mut cx.world.files)
                .init_planet_info(1)
                .unwrap_or_else(|error| panic!("initialize pickup masks: {error}"));
        }
        solar.sys.info.planet_info.scan_retrieve_mask = PlanetInfoManager::new(&mut cx.world.files)
            .get_planet_info(key.0, key.1, key.2, &moons)
            .unwrap_or_else(|error| panic!("reload pickup masks: {error}"))
            .to_array();
        let mut effects = PickupContext::lander(12);
        let disposition = {
            let mut provider = CffiSurfaceGenerator::for_planet_side(
                solar,
                uqm_modes::planets::report::typography::ReportContext {
                    context: context.lease(),
                    resources: Default::default(),
                },
            );
            provider
                .lend(cx, io)
                .pickup(
                    scan,
                    ScanNodeId::new(0).unwrap_or_else(|error| panic!("pickup node: {error:?}")),
                    &mut effects,
                )
                .unwrap_or_else(|error| panic!("registered pickup: {error:?}"))
        };
        let masks = solar.sys.info.planet_info.scan_retrieve_mask;
        assert_eq!(masks[scan as usize] & 1 != 0, disposition.is_retrieved());
        solar.sys.info.planet_info.scan_retrieve_mask =
            roundtrip_masks(&mut cx.world.files, key, &moons, masks);
        assert_eq!(solar.sys.info.planet_info.scan_retrieve_mask, masks);
        result = Some((disposition, effects.effects()));
    });
    let bytes = game
        .world
        .story
        .as_ref()
        .unwrap_or_else(|| panic!("pickup story"))
        .packed();
    game.world.story = Some(uqm_engine::state::game_state::StoryState::from_bytes(
        &bytes,
    ));
    result.unwrap_or_else(|| panic!("pickup dispatch was not invoked"))
}

fn roundtrip_masks(
    files: &mut uqm_engine::world::state_file::StateFileManager,
    key: (usize, usize, usize),
    moons: &[u8],
    masks: [u32; 3],
) -> [u32; 3] {
    let mut files = PlanetInfoManager::new(files);
    files
        .put_planet_info(
            key.0,
            key.1,
            key.2,
            &ScanRetrieveMask::from_array(&masks),
            moons,
        )
        .unwrap_or_else(|error| panic!("persist pickup masks: {error}"));
    files
        .get_planet_info(key.0, key.1, key.2, moons)
        .unwrap_or_else(|error| panic!("reload pickup masks: {error}"))
        .to_array()
}

#[test]
#[serial_test::serial]
fn registered_artifact_pickups_keep_story_masks_and_takeoff_independent() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let _queue = uqm_engine::test_support::native_probe::DrawQueue::init(&renderer);
    use Body::{Moon, Planet};
    let cases = [
        (
            PKUNK_DEFINED,
            Planet(0),
            StoryKey::CLEAR_SPINDLE,
            StoryKey::CLEAR_SPINDLE_ON_SHIP,
            false,
        ),
        (
            DRUUGE_DEFINED,
            Planet(0),
            StoryKey::ROSY_SPHERE,
            StoryKey::ROSY_SPHERE_ON_SHIP,
            false,
        ),
        (
            SUPOX_DEFINED,
            Planet(0),
            StoryKey::ULTRON_CONDITION,
            StoryKey::ULTRON_CONDITION,
            false,
        ),
        (
            URQUAN_WRECK_DEFINED,
            Planet(6),
            StoryKey::PORTAL_KEY,
            StoryKey::PORTAL_KEY_ON_SHIP,
            false,
        ),
        (
            SPATHI_DEFINED,
            Moon { planet: 0, moon: 0 },
            StoryKey::UMGAH_BROADCASTERS,
            StoryKey::UMGAH_BROADCASTERS_ON_SHIP,
            true,
        ),
        (
            BOMB_DEFINED,
            Moon { planet: 5, moon: 1 },
            StoryKey::UTWIG_BOMB,
            StoryKey::UTWIG_BOMB_ON_SHIP,
            true,
        ),
        (
            AQUA_HELIX_DEFINED,
            Planet(0),
            StoryKey::AQUA_HELIX,
            StoryKey::AQUA_HELIX_ON_SHIP,
            true,
        ),
        (
            TAALO_PROTECTOR_DEFINED,
            Moon { planet: 1, moon: 2 },
            StoryKey::TAALO_PROTECTOR,
            StoryKey::TAALO_PROTECTOR_ON_SHIP,
            true,
        ),
        (
            SUN_DEVICE_DEFINED,
            Planet(0),
            StoryKey::SUN_DEVICE,
            StoryKey::SUN_DEVICE_ON_SHIP,
            true,
        ),
        (
            EGG_CASE0_DEFINED,
            Planet(0),
            StoryKey::EGG_CASE0_ON_SHIP,
            StoryKey::EGG_CASE0_ON_SHIP,
            true,
        ),
        (
            EGG_CASE1_DEFINED,
            Planet(0),
            StoryKey::EGG_CASE1_ON_SHIP,
            StoryKey::EGG_CASE1_ON_SHIP,
            true,
        ),
        (
            EGG_CASE2_DEFINED,
            Planet(0),
            StoryKey::EGG_CASE2_ON_SHIP,
            StoryKey::EGG_CASE2_ON_SHIP,
            true,
        ),
        (
            MAIDENS_DEFINED,
            Planet(0),
            StoryKey::SHOFIXTI_MAIDENS,
            StoryKey::MAIDENS_ON_SHIP,
            true,
        ),
        (
            BURVIXESE_DEFINED,
            Moon { planet: 0, moon: 0 },
            StoryKey::BURVIXESE_BROADCASTERS,
            StoryKey::BURV_BROADCASTERS_ON_SHIP,
            true,
        ),
    ];
    for (index, body, acquired, aboard, retrieved) in cases {
        let mut game = campaign();
        game.kernel.renderer = renderer.clone();
        let independent = campaign();
        let (disposition, effects) = pickup(&mut game, index, body, ScanType::Energy);
        assert_eq!(disposition.is_retrieved(), retrieved, "identity {index}");
        assert_eq!(
            effects,
            SpecialPickupEffects {
                crew_killed: 0,
                takeoff_requested: true
            },
            "identity {index}"
        );
        assert_eq!(game.world.flag(acquired), 1, "identity {index}");
        assert_eq!(game.world.flag(aboard), 1, "identity {index}");
        assert_eq!(independent.world.flag(acquired), 0);
        if !retrieved {
            assert_eq!(
                pickup(&mut game, index, body, ScanType::Energy),
                (PickupDisposition::Retain, SpecialPickupEffects::default())
            );
        }
    }
}

#[test]
#[serial_test::serial]
fn retained_ruins_and_vault_progress_do_not_hide_the_report_node() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let _queue = uqm_engine::test_support::native_probe::DrawQueue::init(&renderer);
    for index in [
        YEHAT_DEFINED,
        UTWIG_DEFINED,
        TALKING_PET_DEFINED,
        THRADD_DEFINED,
        ORZ_DEFINED,
        ILWRATH_DEFINED,
        VUX_DEFINED,
        BURVIXESE_DEFINED,
        ZOQFOT_DEFINED,
    ] {
        let mut game = campaign();
        game.kernel.renderer = renderer.clone();
        assert_eq!(
            pickup(&mut game, index, Body::Planet(0), ScanType::Energy),
            (PickupDisposition::Retain, SpecialPickupEffects::default()),
            "identity {index}"
        );
    }
    let mut game = campaign();
    game.kernel.renderer = renderer.clone();
    let vault = Body::Moon { planet: 0, moon: 0 };
    assert_eq!(
        pickup(&mut game, SHIP_VAULT_DEFINED, vault, ScanType::Energy),
        (PickupDisposition::Retain, SpecialPickupEffects::default())
    );
    assert_eq!(game.world.flag(StoryKey::KNOW_SYREEN_VAULT), 1);
    game.world.set_flag(StoryKey::SYREEN_SHUTTLE_ON_SHIP, 1);
    assert!(
        pickup(&mut game, SHIP_VAULT_DEFINED, vault, ScanType::Energy)
            .1
            .takeoff_requested
    );
    assert_eq!(game.world.flag(StoryKey::SHIP_VAULT_UNLOCKED), 1);
    assert_eq!(game.world.flag(StoryKey::SYREEN_SHUTTLE_ON_SHIP), 0);
    assert_eq!(
        pickup(&mut game, SHIP_VAULT_DEFINED, vault, ScanType::Energy),
        (PickupDisposition::Retain, SpecialPickupEffects::default())
    );
}

#[test]
#[serial_test::serial]
fn biological_plot_pickups_and_ruin_visit_bits_use_the_selected_world() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let _queue = uqm_engine::test_support::native_probe::DrawQueue::init(&renderer);
    let mut game = campaign();
    game.kernel.renderer = renderer.clone();
    assert_eq!(
        pickup(
            &mut game,
            SPATHI_DEFINED,
            Body::Planet(0),
            ScanType::Biological
        )
        .0,
        PickupDisposition::Retrieve
    );
    assert_eq!(game.world.flag(StoryKey::SPATHI_CREATURES_EXAMINED), 1);
    assert_eq!(game.world.flag(StoryKey::SPATHI_CREATURES_ELIMINATED), 0);
    let mut game = campaign();
    game.kernel.renderer = renderer.clone();
    assert!(
        pickup(
            &mut game,
            VUX_BEAST_DEFINED,
            Body::Planet(0),
            ScanType::Biological
        )
        .1
        .takeoff_requested
    );
    assert_eq!(game.world.flag(StoryKey::VUX_BEAST), 1);
    assert_eq!(game.world.flag(StoryKey::VUX_BEAST_ON_SHIP), 1);
    let mut game = campaign();
    game.kernel.renderer = renderer.clone();
    assert_eq!(
        pickup(
            &mut game,
            ANDROSYNTH_DEFINED,
            Body::Planet(1),
            ScanType::Energy
        )
        .0,
        PickupDisposition::Retain
    );
    assert_eq!(
        pickup(
            &mut game,
            ANDROSYNTH_DEFINED,
            Body::Planet(1),
            ScanType::Energy
        )
        .0,
        PickupDisposition::Retain
    );
}
