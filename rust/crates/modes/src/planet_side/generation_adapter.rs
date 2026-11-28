//! Selected-body generation and pickup dispatch shared by scan and surface sessions.

use crate::planets::solar_system::SolarSystem;
use crate::planets::solarsys::site::Site;
use uqm_engine::world::planet::NodeInfo;
use uqm_engine::world::{
    generation::{Body, SolarSys},
    StarId,
};
use uqm_engine::{battle::Cx, observe::Io, StoryKey};

use super::creatures::{CreatureCatalog, CreatureKind};
use super::generation::{GeneratedNode, PickupDisposition, SurfaceGenerator};
use super::generation::{GeneratedNodeKind, GenerationService};
use super::generation::{ScanNodeId, ScanType};
use super::model::SurfacePoint;
use super::runtime::AdapterError;
use super::special_effects::PickupContext;

const GENERATE_ALL: u16 = u16::MAX;

use crate::planets::scan;

/// Why a [`CffiSurfaceGenerator`] exists, fixed by its typed constructor.
///
/// Both callers drive the same native node generator, but only a real PlanetSide
/// population may advance the gameplay random stream.  Orbit-scan rendering shares
/// this adapter purely to build its display list, and that is observable, so it
/// must never consume a random value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GeneratorRole {
    /// Real PlanetSide lander population.  Legacy `generateBioNode` stamps each
    /// freshly generated creature on a `TFB_Random()` 0..3 frame, so this
    /// mode draws exactly one gameplay random value per biological node and never for
    /// mineral or energy nodes.
    PlanetSide,
    /// Orbit-scan map rendering.  The scan display list never reads the returned
    /// creature initial frame, so this mode consumes no gameplay random value and
    /// returns a documented deterministic placeholder.
    OrbitScan,
}

/// Frame of the 4-frame life animation a fresh creature starts on.
///
/// Planet-side population invokes `draw` exactly once and normalizes the result to
/// 0..3, at the same semantic point as the legacy `generateBioNode` stamp
/// `SetAbsFrameIndex(life_form, (COUNT)TFB_Random())`.  Orbit-scan
/// rendering never invokes `draw`, so scanning a map from orbit cannot perturb the
/// gameplay random stream.
fn select_initial_frame(role: GeneratorRole, draw: impl FnOnce() -> u32) -> u8 {
    match role {
        GeneratorRole::PlanetSide => (draw() % 4) as u8,
        GeneratorRole::OrbitScan => ORBIT_SCAN_INITIAL_FRAME,
    }
}

/// Deterministic creature frame the orbit-scan renderer ignores, chosen without a
/// gameplay random draw.
const ORBIT_SCAN_INITIAL_FRAME: u8 = 0;

/// Borrowed current-system pointers supplied only at the temporary ABI edge.
pub struct CffiSurfaceGenerator<'a, 'tables> {
    system: &'a mut SolarSys<'tables>,
    star: StarId,
    body: Body,
    in_orbit: bool,
    role: GeneratorRole,
    report_context: Option<crate::planets::report::typography::ReportContext>,
}

impl<'a, 'tables> CffiSurfaceGenerator<'a, 'tables> {
    /// Adapter for a real PlanetSide lander session.  Biological node generation
    /// consumes exactly one gameplay random value per node for the typed 0..3 life
    /// frame, and mining/energy consume nothing.
    pub fn for_planet_side(
        solar: &'a mut SolarSystem,
        report_context: crate::planets::report::typography::ReportContext,
    ) -> Self
    where
        'tables: 'static,
    {
        let star = solar.star();
        let body = solar.require_body();
        let in_orbit = solar.in_orbit();
        Self {
            system: &mut solar.sys,
            star,
            body,
            in_orbit,
            role: GeneratorRole::PlanetSide,
            report_context: Some(report_context),
        }
    }

    /// Adapter for orbit-scan map rendering.  Generation never touches the
    /// gameplay random stream; biological nodes carry a deterministic placeholder
    /// initial frame that the scan display list ignores.
    pub fn for_orbit_scan(
        system: &'a mut SolarSys<'tables>,
        star: StarId,
        body: Body,
        report_context: Option<crate::planets::report::typography::ReportContext>,
    ) -> Self {
        Self {
            system,
            star,
            body,
            in_orbit: true,
            role: GeneratorRole::OrbitScan,
            report_context,
        }
    }

    pub(super) fn retrieval_masks(&self) -> [u32; 3] {
        self.system.info.planet_info.scan_retrieve_mask
    }

    pub fn lend<'s, 'game, 'observer>(
        &'s mut self,
        game: &'s mut Cx<'game>,
        io: &'s mut Io<'observer>,
    ) -> LentSurfaceGenerator<'s, 'game, 'observer, 'a, 'tables> {
        LentSurfaceGenerator {
            site: self,
            game,
            io,
        }
    }
}

impl GenerationService for CffiSurfaceGenerator<'_, '_> {
    fn with_generator<T>(
        &mut self,
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        run: impl FnOnce(&mut dyn SurfaceGenerator) -> T,
    ) -> T {
        run(&mut self.lend(cx, io))
    }
}

pub struct LentSurfaceGenerator<'s, 'game, 'observer, 'site, 'tables> {
    site: &'s mut CffiSurfaceGenerator<'site, 'tables>,
    game: &'s mut Cx<'game>,
    io: &'s mut Io<'observer>,
}

impl LentSurfaceGenerator<'_, '_, '_, '_, '_> {
    fn generate_node(&mut self, scan_type: ScanType, node: u16, info: &mut NodeInfo) -> u16 {
        let game = &*self.game;
        scan::generate(
            crate::planets::generate::generator(self.site.system.star_index()),
            self.site.system,
            self.site.body,
            node,
            scan_type as u8,
            info,
            &*game.world,
        )
    }

    fn pickup_node(
        &mut self,
        scan_type: ScanType,
        node: u16,
        effects: &mut PickupContext,
    ) -> PickupDisposition {
        let game = &mut *self.game;
        let io = &mut *self.io;
        let mut site = Site::new(
            game,
            io,
            self.site.star,
            self.site.system.star_index(),
            self.site.in_orbit,
            effects,
            self.site.report_context.clone(),
        );
        let target = self.site.body;
        site.invoke(self.site.system, |generator, system, host| {
            crate::planets::scan::pickup(generator, system, target, node, scan_type as u8, host)
        })
    }

    fn node_key(&self, node: ScanNodeId) -> (u16, u8, u8, u8) {
        crate::planets::solar_system::BodyLocation::new(self.site.star, self.site.body)
            .node_key(node.get())
    }

    fn pickup_with(
        &mut self,
        scan: ScanType,
        node: ScanNodeId,
        callback: impl FnOnce(&mut Self) -> PickupDisposition,
    ) -> Result<PickupDisposition, AdapterError> {
        {
            // A pickup callback may present a discovery report, and the native
            // report helpers were written for the retired lander loop's ambient
            // batch. Rust holds no such batch, so it owns restoring the depth
            // rather than trusting the callback to leave it untouched.
            let context = self
                .site
                .report_context
                .as_ref()
                .unwrap_or_else(|| panic!("surface pickup requires its retained report context"))
                .context
                .clone();
            let retrieved = super::batch_guard::calling_native_unbatched(
                &context,
                "surface_generator_pickup_batch",
                || callback(self),
            )?;
            if retrieved.is_retrieved() {
                crate::planets::scan::set_node_retrieved(
                    &mut self.site.system.info.planet_info,
                    scan as u8,
                    node.get(),
                );
                if scan == ScanType::Biological {
                    let key = self.node_key(node);
                    {
                        let game = &mut *self.game;
                        let world = &mut *game.world;
                        uqm_engine::state::ffi::with_state_files(world, |files| {
                            files.remove_canned_node(key)
                        })
                    }
                    .map_err(|_| AdapterError::new("canned_node_state"))?;
                }
                self.game
                    .world
                    .set_story_state(StoryKey::PLANETARY_CHANGE, 1);
            }
            Ok(retrieved)
        }
    }
}

impl SurfaceGenerator for LentSurfaceGenerator<'_, '_, '_, '_, '_> {
    fn node_count(&mut self, scan: ScanType) -> Result<u8, AdapterError> {
        {
            let count = self.generate_node(scan, GENERATE_ALL, &mut NodeInfo::default());
            u8::try_from(count).map_err(|_| AdapterError::new("surface_node_count"))
        }
    }

    fn generate(
        &mut self,
        scan: ScanType,
        node: ScanNodeId,
    ) -> Result<GeneratedNode, AdapterError> {
        {
            if scan == ScanType::Biological {
                let key = self.node_key(node);
                if let Some(canned) = {
                    let game = &mut *self.game;
                    let world = &mut *game.world;
                    uqm_engine::state::ffi::with_state_files(world, |files| files.canned_node(key))
                }
                .map_err(|_| AdapterError::new("canned_node_state"))?
                {
                    return Ok(GeneratedNode::from_canister(canned));
                }
            }
            let mut info = NodeInfo::default();
            let _ = self.generate_node(scan, u16::from(node.get()), &mut info);
            let kind = match scan {
                ScanType::Mineral => GeneratedNodeKind::Mineral {
                    category: usize::from(
                        crate::planets::tables::ELEMENT_ARRAY[usize::from(info.type_)] & 0x07,
                    ),
                    gross_size: info.density & 0x07,
                    fine_quantity: info.density >> 8,
                },
                ScanType::Energy => GeneratedNodeKind::Energy,
                ScanType::Biological => {
                    let creature_index =
                        u8::try_from(info.type_).map_err(|_| AdapterError::new("creature_type"))?;
                    let creature = CreatureKind::new(creature_index)
                        .ok_or(AdapterError::new("creature_type"))?;
                    // Legacy `generateBioNode` is only embedded in a real
                    // `generate_planet_side` lander population, never in the orbit
                    // scan render, so only that role draws a random 0..3 frame.
                    let initial_frame =
                        select_initial_frame(self.site.role, uqm_engine::math::random);
                    GeneratedNodeKind::Biological {
                        creature,
                        hit_points: CreatureCatalog::stats(creature).hit_points,
                        initial_frame,
                    }
                }
            };
            Ok(GeneratedNode {
                position: SurfacePoint {
                    x: i32::from(info.loc_pt.x) << 2,
                    y: i32::from(info.loc_pt.y) << 2,
                },
                kind,
            })
        }
    }

    fn can_node(
        &mut self,
        node: ScanNodeId,
        position: SurfacePoint,
        value: u16,
    ) -> Result<(), AdapterError> {
        let (star, planet, moon, node) = self.node_key(node);
        let canned = uqm_engine::world::planet_info::CannedNode {
            star,
            planet,
            moon,
            node,
            value: value as u8,
            x: position.x as i16,
            y: position.y as i16,
        };
        {
            let game = &mut *self.game;
            let world = &mut *game.world;
            uqm_engine::state::ffi::with_state_files(world, |files| files.can_node(canned))
        }
        .map_err(|_| AdapterError::new("canned_node_state"))
    }

    fn pickup(
        &mut self,
        scan: ScanType,
        node: ScanNodeId,
        effects: &mut PickupContext,
    ) -> Result<PickupDisposition, AdapterError> {
        {
            self.pickup_with(scan, node, |this| {
                this.pickup_node(scan, u16::from(node.get()), effects)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_context(
        run: impl FnOnce(&mut Cx<'_>, &mut Io<'_>, crate::planets::report::typography::ReportContext),
    ) {
        let _queue = uqm_engine::test_support::native_probe::DrawQueue::init();

        let mut owners = uqm_engine::Game::new();
        owners.world.set_catalog(std::borrow::Cow::Borrowed(
            &crate::planets::tables::STARMAP_ARRAY,
        ));
        let mut battle = uqm_engine::battle::Battle::new();
        let mut game = Cx::new(
            &mut battle,
            &mut owners.world,
            &mut owners.kernel,
            uqm_engine::math::random,
        );
        let mut observer = uqm_engine::observe::Unobserved;
        let mut io = Io {
            observer: &mut observer,
        };
        let scan = uqm_engine::graphics::context::LoadedContext::create(c"generation-test-scan");
        run(
            &mut game,
            &mut io,
            crate::planets::report::typography::ReportContext {
                context: scan.lease(),
                resources: Default::default(),
            },
        );
    }
    #[test]
    #[serial_test::serial]
    fn unit_build_dispatches_the_same_default_generation_as_production() {
        with_context(|game, io, report| {
            let mut solar = SolarSystem::new(game.world, StarId(0));
            let mut pickup = PickupContext::NoLander;
            {
                let cx = &mut *game;
                let observe = &mut *io;
                let mut site = Site::new(
                    cx,
                    observe,
                    solar.star(),
                    solar.sys.star_index(),
                    false,
                    &mut pickup,
                    None,
                );
                site.invoke(&mut solar.sys, |generator, system, host| {
                    generator.generate_planets(system, host)
                });
            }
            assert!(solar.sys.sun.num_planets > 0);
            solar.enter_inner(0);
            solar.enter_orbit(Body::Planet(0));
            let mut generator = CffiSurfaceGenerator::for_planet_side(&mut solar, report);
            let mut generator = generator.lend(game, io);
            assert_eq!(generator.node_count(ScanType::Energy), Ok(0));
            assert!(generator.node_count(ScanType::Mineral).is_ok());
        });
    }

    #[test]
    #[serial_test::serial]
    fn accepted_live_pickups_update_the_planet_mask_and_dirty_flag() {
        with_context(|game, io, report_context| {
            uqm_engine::state::ffi::rust_init_game_state(game.world);
            game.world.data.flagship.crew_enlisted = 23;
            let mut system = SolarSystem::new(game.world, StarId(0));
            system.sys.sun.num_planets = 1;
            system.enter_inner(0);
            system.enter_orbit(Body::Planet(0));
            let report_color = uqm_engine::graphics::geometry::Color {
                r: 3,
                g: 5,
                b: 7,
                a: 11,
            };
            report_context.context.set_foreground(report_color);
            let observed = std::ptr::from_ref(&*io.observer);
            let mut generator = CffiSurfaceGenerator::for_planet_side(&mut system, report_context);
            let mut generator = generator.lend(game, io);
            assert!(std::ptr::eq(generator.io.observer, observed));
            assert_eq!(generator.site.star, StarId(0));
            assert_eq!(generator.site.body, Body::Planet(0));
            assert!(generator.site.in_orbit);
            let actual = generator
                .site
                .report_context
                .as_ref()
                .unwrap()
                .context
                .foreground();
            assert_eq!((actual.r, actual.g, actual.b, actual.a), (3, 5, 7, 11));
            for (scan, index) in [
                (ScanType::Mineral, 31),
                (ScanType::Energy, 0),
                (ScanType::Biological, 9),
            ] {
                generator
                    .game
                    .world
                    .set_story_state(StoryKey::PLANETARY_CHANGE, 0);
                assert!(generator
                    .pickup_with(scan, ScanNodeId::new(index).unwrap(), |generator| {
                        assert_eq!(generator.game.world.data.flagship.crew_enlisted, 23);
                        PickupDisposition::Retrieve
                    })
                    .unwrap()
                    .is_retrieved());
                assert_eq!(
                    generator.site.system.info.planet_info.scan_retrieve_mask[scan as usize],
                    1 << index
                );
                assert_eq!(
                    generator.game.world.story_state(StoryKey::PLANETARY_CHANGE),
                    1
                );
            }
            generator
                .game
                .world
                .set_story_state(StoryKey::PLANETARY_CHANGE, 0);
            assert!(!generator
                .pickup_with(ScanType::Energy, ScanNodeId::new(1).unwrap(), |_| {
                    PickupDisposition::Retain
                })
                .unwrap()
                .is_retrieved());
            assert_eq!(
                generator.site.system.info.planet_info.scan_retrieve_mask[1],
                1
            );
            assert_eq!(
                generator.game.world.story_state(StoryKey::PLANETARY_CHANGE),
                0
            );
        });
    }

    #[test]
    #[serial_test::serial]
    fn missing_selected_body_is_rejected_before_generation() {
        with_context(|game, _io, report| {
            let mut solar = SolarSystem::new(game.world, StarId(0));
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = CffiSurfaceGenerator::for_planet_side(&mut solar, report);
            }))
            .is_err());
        });
    }

    #[test]
    #[serial_test::serial]
    fn held_pickup_rejects_the_callback_without_persisting_a_node() {
        with_context(|game, io, report| {
            uqm_engine::state::ffi::rust_init_game_state(game.world);
            let mut solar = SolarSystem::new(game.world, StarId(0));
            solar.sys.sun.num_planets = 1;
            solar.enter_inner(0);
            solar.enter_orbit(Body::Planet(0));
            let mut generator = CffiSurfaceGenerator::for_planet_side(&mut solar, report);
            let mut generator = generator.lend(game, io);
            uqm_engine::test_support::native_probe::batch_graphics();
            let result =
                generator.pickup_with(ScanType::Energy, ScanNodeId::new(0).unwrap(), |_| {
                    panic!("held pickup callback ran")
                });
            uqm_engine::test_support::native_probe::unbatch_graphics();
            assert_eq!(
                result,
                Err(AdapterError::new("surface_generator_pickup_batch"))
            );
            assert_eq!(generator.site.retrieval_masks(), [0; 3]);
            assert_eq!(
                generator.game.world.story_state(StoryKey::PLANETARY_CHANGE),
                0
            );
        });
    }

    #[test]
    #[serial_test::serial]
    fn canning_uses_the_supplied_world_and_selected_body_key() {
        with_context(|game, io, report| {
            uqm_engine::state::ffi::rust_init_game_state(game.world);
            let mut solar = SolarSystem::new(game.world, StarId(0));
            solar.sys.sun.num_planets = 1;
            solar.sys.planets[0].num_planets = 1;
            solar.enter_inner(0);
            for body in [Body::Planet(0), Body::Moon { planet: 0, moon: 0 }] {
                solar.enter_orbit(body);
                let key = solar.body_location(body).node_key(31);
                let mut generator =
                    CffiSurfaceGenerator::for_planet_side(&mut solar, report.clone());
                let mut generator = generator.lend(game, io);
                generator
                    .can_node(
                        ScanNodeId::new(31).unwrap(),
                        SurfacePoint { x: 40, y: 30 },
                        12,
                    )
                    .unwrap();
                let canned =
                    uqm_engine::state::ffi::with_state_files(generator.game.world, |files| {
                        files.canned_node(key)
                    })
                    .unwrap()
                    .unwrap();
                assert_eq!((canned.star, canned.planet, canned.moon, canned.node), key);
                assert_eq!((canned.x, canned.y, canned.value), (40, 30, 12));
                solar.finish_orbit();
            }
        });
    }

    #[test]
    fn planet_side_selects_initial_frame_once_and_normalizes_to_0_3() {
        for raw in [0, 1, 2, 3, 4, 5] {
            let draws = std::cell::Cell::new(0);
            let frame = select_initial_frame(GeneratorRole::PlanetSide, || {
                draws.set(draws.get() + 1);
                raw as u32
            });
            assert_eq!(draws.get(), 1, "exactly one draw for generator value {raw}");
            assert_eq!(frame, raw % 4, "initial frame normalized to 0..3");
        }
    }

    #[test]
    fn orbit_scan_never_draws_and_uses_placeholder_frame() {
        let draw = || -> u32 {
            panic!("orbit-scan biological frame must not draw gameplay random");
        };
        let frame = select_initial_frame(GeneratorRole::OrbitScan, draw);
        assert_eq!(frame, ORBIT_SCAN_INITIAL_FRAME);
    }
}
