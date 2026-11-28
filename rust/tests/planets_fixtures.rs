//! The Rust planet port against checked-in outputs of the C original.
//!
//! These fixtures were captured from the C code before `calc.c`, `surface.c`
//! and `orbits.c` were deleted, so this test needs no C and remains the
//! parity proof. `planets_parity` also drives the supplied production record
//! views and native resource boundaries.
#![forbid(unsafe_code)]

use uqm_engine::world::planet::{ElementEntry, NodeInfo, PlanetDesc, PlanetFrame, SystemInfo};
mod planets_common;

use planets_common::default_gen::{
    self, layout_cases, moon_cases, moons_line, nodes_line, planets_line, DefaultOps, Layout,
    NodeKind,
};
use planets_common::topography::{TopoCase, Topography};
use planets_common::{
    collect, orbit_cases, orbit_line, render_fixture, star_type_byte, world_cases, world_line,
    Generators, OrbitCase, Records, WorldCase, PRESET_LIFE,
};
use uqm_engine::math::RandomContext;
use uqm_modes::planets::topography::delta_topography;

const PLAN_DATA: &str = include_str!("fixtures/planets/plan_data.txt");
const WORLDS: &str = include_str!("fixtures/planets/worlds.txt");
const ORBITS: &str = include_str!("fixtures/planets/orbits.txt");
const TOPOGRAPHY: &str = include_str!("fixtures/planets/topography.txt");
const DEFAULT_LAYOUT: &str = include_str!("fixtures/planets/default_layout.txt");
const DEFAULT_NODES: &str = include_str!("fixtures/planets/default_nodes.txt");
const SPECIAL_GENERATORS: &str = include_str!("fixtures/planets/special_generators.txt");

/// Parses the golden planet-frame table captured from the C original.
fn parse_plan_data(text: &str) -> Vec<PlanetFrame> {
    text.lines()
        .map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            let mut elements = [ElementEntry {
                element_type: 0,
                density: 0,
            }; 8];
            for (slot, pair) in fields[3..11].iter().enumerate() {
                let (kind, density) = pair
                    .split_once(':')
                    .unwrap_or_else(|| panic!("element pair"));
                elements[slot] = ElementEntry {
                    element_type: kind
                        .parse()
                        .unwrap_or_else(|error| panic!("element type: {error}")),
                    density: density
                        .parse()
                        .unwrap_or_else(|error| panic!("element density: {error}")),
                };
            }
            PlanetFrame {
                type_: fields[0]
                    .parse()
                    .unwrap_or_else(|error| panic!("type: {error}")),
                base_tectonics: fields[1]
                    .parse()
                    .unwrap_or_else(|error| panic!("tectonics: {error}")),
                atmo_and_density: fields[2]
                    .parse()
                    .unwrap_or_else(|error| panic!("atmo: {error}")),
                useful_elements: elements,
                cmap_instance: c"",
                xlat_tab_instance: c"",
                num_faults: fields[11]
                    .parse()
                    .unwrap_or_else(|error| panic!("faults: {error}")),
                fault_depth: fields[12]
                    .parse()
                    .unwrap_or_else(|error| panic!("depth: {error}")),
                num_blemishes: fields[13]
                    .parse()
                    .unwrap_or_else(|error| panic!("blemishes: {error}")),
                base_elevation: fields[14]
                    .parse()
                    .unwrap_or_else(|error| panic!("elevation: {error}")),
            }
        })
        .collect()
}

#[test]
fn sol_layout_and_scans_match_the_c_fixtures() {
    use planets_common::sol::{render_layout, render_scans, RustSol};
    let layout = render_layout(&mut RustSol);
    let scans = render_scans(&mut RustSol);
    assert_eq!(layout.lines().count(), 3_312);
    assert_eq!(scans.lines().count(), 15_120);
    assert_eq!(layout, include_str!("fixtures/planets/sol_layout.txt"));
    assert_eq!(scans, include_str!("fixtures/planets/sol_scans.txt"));
}

#[test]
fn planetary_analysis_and_nodes_match_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    assert_eq!(table.len(), 59);
    let records = world_records(&table);
    assert_eq!(render_fixture(&records), WORLDS);
}

#[test]
fn special_generators_match_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    let text =
        planets_common::special_gen::render(&mut rust_special::RustSpecial { table: &table });
    assert_eq!(text, SPECIAL_GENERATORS);
}

#[test]
fn mycon_full_fields_and_scan_buffers_match_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    let text = planets_common::mycon::render(&mut planets_common::mycon::RustMycon(&table));
    assert_eq!(text.lines().count(), 5_160);
    assert_eq!(text, include_str!("fixtures/planets/mycon.txt"));
}

#[test]
fn sol_orbital_full_info_and_rng_match_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    let text =
        planets_common::sol_orbital::render(&mut planets_common::sol_orbital::Rust(&table), &table);
    assert_eq!(text.lines().count(), 3_168);
    assert_eq!(text, include_str!("fixtures/planets/sol_orbital.txt"));
}

#[test]
fn fault_line_topography_matches_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    let text = planets_common::topography::render(&mut RustTopography, &table);
    assert_eq!(text, TOPOGRAPHY);
}

/// `delta_topography` called directly over a seeded private stream.
struct RustTopography;

impl Topography for RustTopography {
    fn run(&mut self, case: &TopoCase, map: &mut [i8]) -> u32 {
        let mut rng = RandomContext::with_seed(case.seed);
        delta_topography(
            &mut rng,
            case.iterations,
            map,
            case.width,
            case.height,
            case.depth_delta,
        );
        rng.reseed(1)
    }
}

#[test]
fn default_generator_layout_matches_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    let mut ops = RustDefault::new(&table);
    let planets = collect(layout_cases(), layout_cases(), |case| {
        planets_line(&mut ops, case)
    });
    let moons = collect(moon_cases(), moon_cases(), |case| {
        moons_line(&mut ops, case)
    });
    let text = format!("{}{}", render_fixture(&planets), render_fixture(&moons));
    assert_eq!(text, DEFAULT_LAYOUT);
}

#[test]
fn default_generator_nodes_match_the_c_fixture() {
    let table = parse_plan_data(PLAN_DATA);
    let mut generators = RustGenerators::new(&table);
    let mut ops = RustDefault::new(&table);
    let records = collect(world_cases(false), world_cases(true), |case| {
        nodes_line(&mut ops, case, generators.analyze(case))
    });
    assert_eq!(render_fixture(&records), DEFAULT_NODES);
}

/// `uqm_modes::planets::generate::default` called directly.
struct RustDefault<'a> {
    table: &'a [PlanetFrame],
    rng: RandomContext,
}

impl<'a> RustDefault<'a> {
    fn new(table: &'a [PlanetFrame]) -> Self {
        Self {
            table,
            rng: RandomContext::with_seed(1),
        }
    }

    fn blank_descs(count: usize) -> Vec<PlanetDesc> {
        (0..count).map(|_| Default::default()).collect()
    }
}

impl DefaultOps for RustDefault<'_> {
    fn planets(&mut self, star_size: u8, star_color: u8, seed: u32) -> Layout {
        use uqm_modes::planets::generate::default::generate_planets;

        let mut descs = Self::blank_descs(16);
        self.rng.reseed(seed);
        let drawn = generate_planets(&mut self.rng, self.table, star_size, star_color, &mut descs);
        Layout {
            worlds: descs[..usize::from(drawn)]
                .iter()
                .map(default_gen::world_of)
                .collect(),
            drawn,
            rng: self.rng.seed(),
        }
    }

    fn moons(&mut self, star_size: u8, star_color: u8, seed: u32, count: u8) -> Layout {
        use uqm_modes::planets::generate::default::generate_moons;

        let mut descs = Self::blank_descs(usize::from(count));
        self.rng.reseed(seed);
        generate_moons(&mut self.rng, star_size, star_color, count, &mut descs);
        Layout {
            worlds: descs.iter().map(default_gen::world_of).collect(),
            drawn: 0,
            rng: self.rng.seed(),
        }
    }

    fn nodes(
        &mut self,
        kind: NodeKind,
        info: &SystemInfo,
        which: u16,
        node: &mut NodeInfo,
    ) -> (u16, u32) {
        use uqm_modes::planets::generate::default as gen;

        let rng = &mut self.rng;
        let count = match kind {
            NodeKind::Minerals => {
                gen::generate_minerals(rng, info, frame_for(self.table, info), which, node)
            }
            NodeKind::Energy => gen::generate_energy(),
            NodeKind::Life => {
                gen::generate_life(rng, info, frame_for(self.table, info), which, node)
            }
            NodeKind::Artifact => gen::generate_artifact(rng, info, which, node),
            NodeKind::Ruins => gen::generate_ruins(rng, info, which, node),
        };
        (count, rng.seed())
    }
}

#[test]
fn orbit_layout_matches_the_c_fixture() {
    let records = orbit_records();
    assert_eq!(render_fixture(&records), ORBITS);
}

// The Rust port called directly, with no C state.

struct RustGenerators<'a> {
    table: &'a [PlanetFrame],
    rng: uqm_engine::math::RandomContext,
}

impl<'a> RustGenerators<'a> {
    fn new(table: &'a [PlanetFrame]) -> Self {
        Self {
            table,
            rng: uqm_engine::math::RandomContext::with_seed(1),
        }
    }
}

impl Generators for RustGenerators<'_> {
    fn analyze(&mut self, case: &WorldCase) -> SystemInfo {
        use uqm_modes::planets::generate::calc::{
            do_planetary_analysis, AnalysisSite, StarDescription,
        };

        let mut info: SystemInfo = Default::default();
        let desc = PlanetDesc {
            rand_seed: case.rand_seed,
            data_index: case.data_index,
            radius: case.desc_radius,
            ..Default::default()
        };
        do_planetary_analysis(
            &mut self.rng,
            self.table,
            StarDescription {
                size: case.star_size,
                star_type: star_type_byte(case),
            },
            AnalysisSite {
                parent_radius: case.parent_radius,
                is_orbit_entry: case.is_orbit_entry,
            },
            &mut info,
            &desc,
        );
        info
    }

    fn minerals(&mut self, info: &SystemInfo, which: u16, node: &mut NodeInfo) -> u16 {
        uqm_modes::planets::generate::surface::generate_mineral_deposits(
            &mut self.rng,
            info,
            frame_for(self.table, info),
            which,
            node,
        )
    }

    fn life(&mut self, info: &SystemInfo, which: u16, node: &mut NodeInfo) -> u16 {
        uqm_modes::planets::generate::surface::generate_life_forms(
            &mut self.rng,
            info,
            frame_for(self.table, info),
            which,
            node,
        )
    }

    fn preset_life(&mut self, info: &SystemInfo, which: u16, node: &mut NodeInfo) -> u16 {
        let types = &PRESET_LIFE[..PRESET_LIFE.len() - 1];
        uqm_modes::planets::generate::surface::generate_preset_life(
            &mut self.rng,
            info,
            types,
            which,
            node,
        )
    }

    fn random_nodes(&mut self, info: &SystemInfo, which: u16, node: &mut NodeInfo) -> u16 {
        uqm_modes::planets::generate::surface::generate_random_nodes(
            &mut self.rng,
            info,
            1,
            4,
            9,
            which,
            node,
        )
    }

    fn fill_orbits(&mut self, case: &OrbitCase, descs: &mut [PlanetDesc]) -> Option<u8> {
        use uqm_modes::planets::generate::orbits::{fill_orbits, OrbitRequest};

        self.rng.reseed(case.seed);
        fill_orbits(
            &mut self.rng,
            OrbitRequest {
                star_size: case.star_size,
                star_color: case.star_color,
                num_planets: case.mode.num_planets(),
                generating_moons: case.mode.generating_moons(),
                types_defined: case.mode.types_defined(),
            },
            descs,
        )
    }
}

fn world_records(table: &[PlanetFrame]) -> Records {
    let mut generators = RustGenerators::new(table);
    let base = table.as_ptr() as usize;
    collect(world_cases(false), world_cases(true), |case| {
        world_line(&mut generators, case, base)
    })
}

fn orbit_records() -> Records {
    let table: Vec<PlanetFrame> = Vec::new();
    let mut generators = RustGenerators::new(&table);
    collect(orbit_cases(false), orbit_cases(true), |case| {
        orbit_line(&mut generators, case)
    })
}

mod rust_special {
    use std::fmt::Write as _;
    use uqm_engine::StoryKey;

    use crate::planets_common::special_gen::{desc_of, Desc, SpecialOps};
    use crate::planets_common::{fresh_node, scan_seeds, write_node};
    use uqm_engine::math::RandomContext;
    use uqm_engine::world::planet::{NodeInfo, PlanetDesc, PlanetFrame, SystemInfo};
    use uqm_modes::battle::gendef::{
        AQUA_HELIX_DEFINED, BOMB_DEFINED, EGG_CASE0_DEFINED, MYCON_DEFINED, ORZ_DEFINED,
        SUN_DEVICE_DEFINED, TAALO_PROTECTOR_DEFINED, THRADD_DEFINED, UTWIG_DEFINED,
    };
    use uqm_modes::planets::generate::consts::star_color;
    use uqm_modes::planets::generate::special::{Body, Story};
    use uqm_modes::planets::generate::{
        andro, burv, chmmr, colony, dru, ilw, myc, orz, pet, pku, rainbow, shof, slylandro, sup,
        syreen, thrad, trap, utw, vault, wreck, yehat, zoq,
    };

    /// A game state whose only flag is `name`.
    struct OneFlag(StoryKey, bool);

    impl Story for OneFlag {
        fn flag(&self, name: StoryKey) -> u32 {
            assert_eq!(name, self.0);
            u32::from(self.1)
        }
        fn set_flag(&mut self, name: StoryKey, _value: u32) {
            panic!("unexpected write of {name:?}");
        }
        fn word(&self, name: uqm_engine::world::story::StoryWordKey) -> u32 {
            panic!("unexpected read of {name:?}");
        }
        fn set_word(&mut self, name: uqm_engine::world::story::StoryWordKey, _value: u32) {
            panic!("unexpected write of {name:?}");
        }
    }

    /// The Rust port called directly.
    pub struct RustSpecial<'a> {
        pub table: &'a [PlanetFrame],
    }

    impl SpecialOps for RustSpecial<'_> {
        fn layout(&mut self, system: &str, case: (u8, u8, u32)) -> (Vec<Desc>, u8, u32) {
            let mut rng = RandomContext::with_seed(case.2);
            let mut planets: Vec<PlanetDesc> = vec![Default::default(); 16];
            let drawn = match system {
                "colony" => colony::generate_planets(
                    &mut rng,
                    case.0,
                    star_color((case.1 << 5) | 0b101),
                    &mut planets,
                ),
                "chmmr0" | "chmmr1" => chmmr::generate_planets(
                    &mut rng,
                    self.table,
                    case.0,
                    case.1,
                    &mut planets,
                    &OneFlag(StoryKey::CHMMR_UNLEASHED, system == "chmmr1"),
                ),
                "aqua" | "thrad" => thrad::generate_planets(
                    &mut rng,
                    self.table,
                    case.0,
                    case.1,
                    &mut planets,
                    if system == "aqua" {
                        AQUA_HELIX_DEFINED
                    } else {
                        THRADD_DEFINED
                    },
                ),
                "utw" | "bomb" => utw::generate_planets(
                    &mut rng,
                    self.table,
                    case.0,
                    case.1,
                    &mut planets,
                    if system == "utw" {
                        UTWIG_DEFINED
                    } else {
                        BOMB_DEFINED
                    },
                ),
                "shof" => shof::generate_planets(
                    &mut rng,
                    case.0,
                    star_color((case.1 << 5) | 0b101),
                    &mut planets,
                ),
                "orz" | "taalo" => orz::generate_planets(
                    &mut rng,
                    self.table,
                    case.0,
                    case.1,
                    &mut planets,
                    if system == "orz" {
                        ORZ_DEFINED
                    } else {
                        TAALO_PROTECTOR_DEFINED
                    },
                ),
                other => {
                    let hook = match other {
                        "myc" => myc::generate_planets,
                        "zoq" => zoq::generate_planets,
                        "andro" => andro::generate_planets,
                        "pet" => pet::generate_planets,
                        "ilw" => ilw::generate_planets,
                        "burv" => burv::generate_planets,
                        "pku" => pku::generate_planets,
                        "sup" => sup::generate_planets,
                        "dru" => dru::generate_planets,
                        "yehat" => yehat::generate_planets,
                        "rainbow" => rainbow::generate_planets,
                        "syreen" => syreen::generate_planets,
                        "trap" => trap::generate_planets,
                        "sly" => slylandro::generate_planets,
                        _ => panic!("no such system {other}"),
                    };
                    hook(&mut rng, self.table, case.0, case.1, &mut planets)
                }
            };
            (planets.iter().map(desc_of).collect(), drawn, rng.seed())
        }

        fn moons(
            &mut self,
            system: &str,
            planet_i: usize,
            case: (u8, u8, u32, u8),
        ) -> (Vec<Desc>, u32) {
            let mut rng = RandomContext::with_seed(case.2);
            let mut moons: Vec<PlanetDesc> = vec![Default::default(); 4];
            let hook = match system {
                "syreen" => syreen::generate_moons,
                "chmmr" => chmmr::generate_moons,
                "burv" => burv::generate_moons,
                other => panic!("no such system {other}"),
            };
            hook(
                &mut rng,
                case.0,
                star_color((case.1 << 5) | 0b101),
                case.3,
                &mut moons,
                Body::Planet(planet_i as u8),
            );
            (moons.iter().map(desc_of).collect(), rng.seed())
        }

        fn energy(&mut self, system: &str, body: Body, seed: u32) -> String {
            let taken = OneFlag(StoryKey::BURVIXESE_BROADCASTERS, system == "burv1");
            let burv = |rng: &mut RandomContext,
                        info: &SystemInfo,
                        body: Body,
                        which: u16,
                        node: &mut NodeInfo| {
                burv::generate_energy(rng, info, body, which, node, &taken)
            };
            let helix = OneFlag(StoryKey::AQUA_HELIX, system == "aqua1");
            let thraddash = |rng: &mut RandomContext,
                             info: &SystemInfo,
                             body: Body,
                             which: u16,
                             node: &mut NodeInfo| {
                let star_index = if system.starts_with("aqua") {
                    AQUA_HELIX_DEFINED
                } else {
                    THRADD_DEFINED
                };
                thrad::generate_energy(rng, info, star_index, body, which, node, &helix)
            };
            let bomb = OneFlag(StoryKey::UTWIG_BOMB, system == "bomb1");
            let utwig = |rng: &mut RandomContext,
                         info: &SystemInfo,
                         body: Body,
                         which: u16,
                         node: &mut NodeInfo| {
                let star_index = if system == "utw" {
                    UTWIG_DEFINED
                } else {
                    BOMB_DEFINED
                };
                utw::generate_energy(rng, info, star_index, body, which, node, &bomb)
            };
            let sun_device = OneFlag(StoryKey::SUN_DEVICE, system == "sun1");
            let mycon = |rng: &mut RandomContext,
                         info: &SystemInfo,
                         body: Body,
                         which: u16,
                         node: &mut NodeInfo| {
                let star_index = match system {
                    "myc" => MYCON_DEFINED,
                    "egg" => EGG_CASE0_DEFINED,
                    _ => SUN_DEVICE_DEFINED,
                };
                myc::generate_energy(
                    rng,
                    info,
                    myc::EnergyContext {
                        star_index,
                        report_loaded: crate::planets_common::mycon::REPORT_LOADED.get(),
                    },
                    body,
                    which,
                    node,
                    &sun_device,
                )
            };
            let device = OneFlag(StoryKey::TAALO_PROTECTOR, system == "taalo1");
            let orz = |rng: &mut RandomContext,
                       info: &SystemInfo,
                       body: Body,
                       which: u16,
                       node: &mut NodeInfo| {
                let star_index = if system == "orz" {
                    ORZ_DEFINED
                } else {
                    TAALO_PROTECTOR_DEFINED
                };
                orz::generate_energy(rng, info, star_index, body, which, node, &device)
            };
            let hook: &dyn Fn(&mut RandomContext, &SystemInfo, Body, u16, &mut NodeInfo) -> u16 =
                match system {
                    "orz" | "taalo0" | "taalo1" => &orz,
                    "andro" => &andro::generate_energy,
                    "pet" => &pet::generate_energy,
                    "zoq" => &|rng, info, body, which, node| {
                        zoq::generate_energy(rng, info, body, which, node)
                    },
                    "burv0" | "burv1" => &burv,
                    "aqua0" | "aqua1" | "thrad" => &thraddash,
                    "utw" | "bomb0" | "bomb1" => &utwig,
                    "myc" | "sun0" | "sun1" | "egg" => &mycon,
                    "yehat" => &yehat::generate_energy,
                    "ilw" => &ilw::generate_energy,
                    "pku" => &pku::generate_energy,
                    "sup" => &sup::generate_energy,
                    "dru" => &dru::generate_energy,
                    "vault" => &vault::generate_energy,
                    "wreck" => &wreck::generate_energy,
                    other => panic!("no such system {other}"),
                };
            let mut info: SystemInfo = Default::default();
            info.planet_info.scan_seed = scan_seeds(seed);
            let mut out = String::new();
            let mut rng = RandomContext::with_seed(seed);
            let mut node = fresh_node();
            let count = hook(&mut rng, &info, body, !0, &mut node);
            let _ = write!(out, "{count}@{}[", rng.seed());
            for which in 0..count.min(32) {
                rng.reseed(seed);
                let mut node = fresh_node();
                let ret = hook(&mut rng, &info, body, which, &mut node);
                write_node(&mut out, ret, &node);
                let _ = write!(out, "@{};", rng.seed());
            }
            out.push(']');
            out
        }
    }
}

#[test]
fn late_generators_full_fields_match_c_fixtures() {
    use planets_common::late_gen::{render, Kind, Rust};
    let table = parse_plan_data(PLAN_DATA);
    for (kind, name, count) in [
        (Kind::Vux, "vux.txt", 14256),
        (Kind::Samatra, "samatra.txt", 1548),
        (Kind::Spathi, "spathi.txt", 5112),
    ] {
        let text = render(kind, &table, &mut Rust(&table));
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/planets")
            .join(name);
        assert_eq!(text.lines().count(), count, "{name:?}");
        assert_eq!(text, std::fs::read_to_string(path).unwrap(), "{name:?}");
    }
}

/// Resolve an analysed fixture record against the table that owns its frame.
pub fn frame_for<'a>(table: &'a [PlanetFrame], info: &SystemInfo) -> &'a PlanetFrame {
    table
        .iter()
        .find(|frame| std::ptr::eq(*frame, info.planet_info.plan_data_ptr))
        .unwrap_or_else(|| panic!("analysis frame belongs to the fixture table"))
}
