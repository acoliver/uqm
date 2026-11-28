//! Full-field Mycon layout and scan records, shared by pure and linked tests.

use std::fmt::Write as _;
use uqm_engine::world::planet::{NodeInfo, PlanetDesc, PlanetFrame, SystemInfo};
use uqm_engine::StoryKey;

use super::{fresh_node, scan_seeds};
use uqm_engine::math::RandomContext;
use uqm_modes::battle::gendef::{
    EGG_CASE0_DEFINED, EGG_CASE1_DEFINED, EGG_CASE2_DEFINED, MYCON_DEFINED, SUN_DEVICE_DEFINED,
};
use uqm_modes::planets::generate::myc;
use uqm_modes::planets::generate::special::{Body, Story};
use uqm_modes::planets::generate::surface::ENERGY_SCAN;

const STARS: [u8; 5] = [
    MYCON_DEFINED,
    SUN_DEVICE_DEFINED,
    EGG_CASE0_DEFINED,
    EGG_CASE1_DEFINED,
    EGG_CASE2_DEFINED,
];
const BODIES: [Body; 5] = [
    Body::Planet(0),
    Body::Planet(1),
    Body::Moon { planet: 0, moon: 0 },
    Body::Moon { planet: 0, moon: 1 },
    Body::Moon { planet: 1, moon: 0 },
];

#[derive(Clone, Copy, Debug)]
pub struct ScanCase {
    pub star: u8,
    pub body: Body,
    pub taken: bool,
    pub strings: bool,
    pub retrieved: bool,
    pub seed: u32,
    pub which: u16,
    pub life: bool,
}

pub trait MyconOps {
    fn layout(
        &mut self,
        star: u8,
        case: (u8, u8, u32),
        planets: &mut [PlanetDesc],
    ) -> (bool, u8, u32);
    fn scan(&mut self, case: ScanCase, node: &mut NodeInfo) -> (u16, u32);
}

thread_local! {
    /// Whether the scanned planet's discovery report is loaded, for the energy hook.
    pub static REPORT_LOADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn scan_info(case: ScanCase) -> SystemInfo {
    let mut info: SystemInfo = Default::default();
    info.planet_info.scan_seed = scan_seeds(case.seed);
    info.planet_info.scan_retrieve_mask[ENERGY_SCAN] = u32::from(case.retrieved);
    REPORT_LOADED.set(case.strings);
    info
}

pub fn render(ops: &mut impl MyconOps) -> String {
    let mut out = String::new();
    for star in STARS {
        for size in 0..3 {
            for color in 0..6 {
                for seed in [7_919, 15_838, 23_757, 190_056] {
                    let mut planets: Vec<PlanetDesc> = vec![Default::default(); 16];
                    for (i, desc) in planets.iter_mut().enumerate() {
                        desc.rand_seed = 0xfeed_0000 + i as u32;
                        desc.num_planets = 0x7f;
                        desc.radius = -17;
                        desc.location.x = -23;
                        desc.location.y = 29;
                        desc.temp_color.r = 31;
                        desc.temp_color.g = 37;
                        desc.temp_color.b = 41;
                        desc.temp_color.a = 43;
                        desc.next_index = 47;
                        desc.image.origin.x = -53;
                        desc.image.origin.y = 59;
                    }
                    let case = (size, color, seed);
                    let result = ops.layout(star, case, &mut planets);
                    // Debug includes every field, including null frame/parent handles.
                    let _ = writeln!(out, "layout {star} {case:?} {result:?} {planets:?}");
                }
            }
        }
    }
    for star in STARS {
        for body in BODIES {
            for taken in [false, true] {
                for strings in [false, true] {
                    for retrieved in [false, true] {
                        for seed in [104_729, 209_458, 4_189_160] {
                            for which in [0, 1, 32, u16::MAX] {
                                for life in [false, true] {
                                    let case = ScanCase {
                                        star,
                                        body,
                                        taken,
                                        strings,
                                        retrieved,
                                        seed,
                                        which,
                                        life,
                                    };
                                    let mut nodes = [fresh_node(); 3];
                                    let result = ops.scan(case, &mut nodes[1]);
                                    assert_eq!(
                                        format!("{:?}", nodes[0]),
                                        format!("{:?}", fresh_node())
                                    );
                                    assert_eq!(
                                        format!("{:?}", nodes[2]),
                                        format!("{:?}", fresh_node())
                                    );
                                    let _ = writeln!(out, "scan {case:?} {result:?} {nodes:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    super::record_labels::captured_labels(out)
}

struct SunDevice(bool);

impl Story for SunDevice {
    fn flag(&self, name: StoryKey) -> u32 {
        assert_eq!(name, StoryKey::SUN_DEVICE);
        u32::from(self.0)
    }
    fn set_flag(&mut self, _name: StoryKey, _value: u32) {
        panic!("scan hooks do not write story flags");
    }
    fn word(&self, _name: uqm_engine::world::story::StoryWordKey) -> u32 {
        panic!("scan hooks do not read group references");
    }
    fn set_word(&mut self, _name: uqm_engine::world::story::StoryWordKey, _value: u32) {
        panic!("scan hooks do not write group references");
    }
}

pub struct RustMycon<'a>(pub &'a [PlanetFrame]);

impl MyconOps for RustMycon<'_> {
    fn layout(
        &mut self,
        _star: u8,
        case: (u8, u8, u32),
        planets: &mut [PlanetDesc],
    ) -> (bool, u8, u32) {
        let mut rng = RandomContext::with_seed(case.2);
        let drawn = myc::generate_planets(&mut rng, self.0, case.0, case.1, planets);
        (true, drawn, rng.seed())
    }

    fn scan(&mut self, case: ScanCase, node: &mut NodeInfo) -> (u16, u32) {
        let mut rng = RandomContext::with_seed(case.seed);
        let count = if case.life {
            myc::generate_life()
        } else {
            myc::generate_energy(
                &mut rng,
                &scan_info(case),
                myc::EnergyContext {
                    star_index: case.star,
                    report_loaded: case.strings,
                },
                case.body,
                case.which,
                node,
                &SunDevice(case.taken),
            )
        };
        (count, rng.seed())
    }
}
