//! Planet scanning, scan-node callbacks, and lander dispatch from `scan.c`.

pub mod state;

use uqm_engine::world::planet::{NodeInfo, PlanetInfo};
fn scan_value(value: i64, suffix: &str) -> String {
    if value >= 1000 {
        format!("{}.{}{}", value / 100, (value / 10) % 10, suffix)
    } else {
        format!("{}.{:02}{}", value / 100, value % 100, suffix)
    }
}

fn planet_mass(radius: u16, density: u16) -> i32 {
    let radius = u32::from(radius);
    let cube = radius.wrapping_mul(radius).wrapping_mul(radius);
    let mass = (i64::from(cube) / 100 * i64::from(density) + 5000) / 10000;
    if mass == 0 {
        1
    } else {
        mass as i32
    }
}

fn landing_fuel(gravity: u16) -> u16 {
    gravity.wrapping_shl(1).min(300)
}

fn move_cursor(position: (i16, i16), dx: i16, dy: i16, width: i16) -> (i16, i16) {
    let (mut x, mut y) = position;
    if dx != 0 {
        x += dx << 2;
        if x < 0 {
            x += width << 2;
        } else if x >= width << 2 {
            x -= width << 2;
        }
    }
    if dy != 0 {
        y += dy << 2;
        if !(0..75 << 2).contains(&y) {
            y = position.1;
        }
    }
    (x, y)
}

use crate::planets::generate::Generator;
use uqm_engine::world::generation::{Body, SolarSys};

pub fn generate(
    generator: &Generator,
    system: &mut SolarSys<'_>,
    body: Body,
    node: u16,
    scan: u8,
    info: &mut NodeInfo,
    host: &dyn crate::planets::generate::special::Story,
) -> u16 {
    match scan {
        0 => generator.generate_minerals(system, body, node, info, host),
        1 => generator.generate_energy(system, body, node, info, host),
        2 => generator.generate_life(system, body, node, info, host),
        _ => panic!("invalid scan type {scan}"),
    }
}

pub fn pickup(
    generator: &Generator,
    system: &mut SolarSys<'_>,
    body: Body,
    node: u16,
    scan: u8,
    host: &mut crate::planets::solarsys::site::Site<'_, '_, '_>,
) -> crate::planet_side::generation::PickupDisposition {
    crate::planet_side::generation::PickupDisposition::from_retrieved(match scan {
        0 => generator.pickup_minerals(system, body, node, host),
        1 => generator.pickup_energy(system, body, node, host),
        2 => generator.pickup_life(system, body, node, host),
        _ => panic!("invalid scan type {scan}"),
    })
}

pub(crate) fn is_node_retrieved(info: &PlanetInfo, scan: u8, node: u8) -> bool {
    (info.scan_retrieve_mask[usize::from(scan)] & (1_u32 << node)) != 0
}
#[cfg(test)]
fn count_nodes_retrieved(info: &PlanetInfo, scan: u8) -> u16 {
    info.scan_retrieve_mask[usize::from(scan)].count_ones() as u16
}
pub(crate) fn set_node_retrieved(info: &mut PlanetInfo, scan: u8, node: u8) {
    info.scan_retrieve_mask[usize::from(scan)] |= 1_u32 << node;
}
#[cfg(test)]
fn set_node_not_retrieved(info: &mut PlanetInfo, scan: u8, node: u8) {
    info.scan_retrieve_mask[usize::from(scan)] &= !(1_u32 << node);
}

pub(crate) mod live;

pub(crate) fn repair_back_rect(
    context: &uqm_engine::graphics::context::ContextLease,
    rect: &crate::comm::locdata::CRect,
) {
    let old = context.clip_rect();
    let mut new = uqm_engine::graphics::geometry::Rect {
        corner: uqm_engine::graphics::geometry::Point {
            x: rect.corner.x + old.corner.x,
            y: rect.corner.y + old.corner.y,
        },
        extent: uqm_engine::graphics::geometry::Extent {
            width: rect.width,
            height: rect.height,
        },
    };
    new.extent.height += new.corner.y & 1;
    new.corner.y &= !1;
    context.restore_screen_region(new);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_operations_borrow_the_selected_planet_info() {
        let read: fn(&PlanetInfo, u8, u8) -> bool = is_node_retrieved;
        let write: fn(&mut PlanetInfo, u8, u8) = set_node_retrieved;
        let mut info = PlanetInfo::default();
        write(&mut info, 2, 31);
        assert!(read(&info, 2, 31));
        assert!(!read(&info, 0, 31));
    }

    #[test]
    fn retrieval_masks_keep_scan_types_and_all_32_nodes_independent() {
        let mut info = PlanetInfo::default();
        for scan in 0..3 {
            for node in 0..32 {
                assert!(!is_node_retrieved(&info, scan, node));
                set_node_retrieved(&mut info, scan, node);
                assert!(is_node_retrieved(&info, scan, node));
                assert_eq!(count_nodes_retrieved(&info, scan), u16::from(node) + 1);
            }
        }
        for scan in 0..3 {
            set_node_not_retrieved(&mut info, scan, 31);
            set_node_not_retrieved(&mut info, scan, 0);
            assert_eq!(count_nodes_retrieved(&info, scan), 30);
            assert_eq!(info.scan_retrieve_mask[usize::from(scan)], 0x7fff_fffe);
        }
    }

    #[test]
    fn scan_generation_dispatches_sol_body_and_scan_kind() {
        use crate::planets::generate::testing::{with_empty, NoEffects};
        with_empty(|system| {
            system.sun.num_planets = 9;
            system.planets[2].num_planets = 2;
            let body = Body::Moon { planet: 2, moon: 1 };
            let mut info = NodeInfo::default();
            let story = uqm_engine::world::story::StoryState::new();
            let generator = crate::planets::generate::generator(
                crate::planets::generate::identities::SOL_DEFINED,
            );
            assert_eq!(
                generate(generator, system, body, u16::MAX, 1, &mut info, &story),
                1
            );
            assert_eq!(
                generate(generator, system, body, u16::MAX, 2, &mut info, &NoEffects),
                10
            );
            assert_eq!(
                generate(
                    generator,
                    system,
                    Body::Planet(0),
                    u16::MAX,
                    2,
                    &mut info,
                    &NoEffects
                ),
                0
            );
        });
    }

    #[test]
    fn sol_energy_scan_borrows_story_without_effects_or_random_draws() {
        use crate::planets::generate::{
            consts::{MAP_HEIGHT, MAP_WIDTH},
            special::Story,
            testing::{with_empty, NoEffects},
            Generator,
        };
        use uqm_engine::{world::story::StoryState, StoryKey};

        for moonbase_destroyed in [0, 1] {
            for found_pluto_spathi in [0, 1] {
                let mut story = StoryState::new();
                story.set_flag(StoryKey::MOONBASE_DESTROYED, moonbase_destroyed);
                story.set_flag(StoryKey::FOUND_PLUTO_SPATHI, found_pluto_spathi);
                let before = *story.as_bytes();
                with_empty(|system| {
                    let seed = system.rng.seed();
                    let story_view: &dyn Story = &story;
                    for (body, taken, location) in [
                        (
                            Body::Moon { planet: 2, moon: 1 },
                            moonbase_destroyed,
                            (MAP_WIDTH * 3 / 4, MAP_HEIGHT / 4),
                        ),
                        (Body::Planet(8), found_pluto_spathi, (20, MAP_HEIGHT - 8)),
                    ] {
                        let mut info = NodeInfo::default();
                        let count = generate(
                            &Generator::Sol,
                            system,
                            body,
                            u16::MAX,
                            1,
                            &mut info,
                            story_view,
                        );
                        assert_eq!(count, u16::from(taken == 0));
                        if taken == 0 {
                            assert_eq!(info.loc_pt.x, location.0 as i16);
                            assert_eq!(info.loc_pt.y, location.1 as i16);
                        }
                    }
                    assert_eq!(
                        generate(
                            &Generator::Sol,
                            system,
                            Body::Planet(0),
                            u16::MAX,
                            1,
                            &mut NodeInfo::default(),
                            &NoEffects
                        ),
                        0
                    );
                    assert_eq!(system.rng.seed(), seed);
                });
                assert_eq!(story.as_bytes(), &before);
            }
        }
    }

    #[test]
    fn scan_values_preserve_c_decimal_precision_boundary() {
        for (value, expected) in [
            (0, "0.00"),
            (1, "0.01"),
            (99, "0.99"),
            (100, "1.00"),
            (999, "9.99"),
            (1000, "10.0"),
            (1059, "10.5"),
        ] {
            assert_eq!(scan_value(value, ""), expected);
        }
        assert_eq!(scan_value(125, " e.s."), "1.25 e.s.");
    }
    #[test]
    fn mass_uses_original_integer_order_and_minimum() {
        assert_eq!(planet_mass(100, 100), 100);
        assert_eq!(planet_mass(1, 1), 1);
        assert_eq!(planet_mass(120, 80), 138);
        assert_eq!(planet_mass(200, 100), 800);
    }
    #[test]
    fn landing_fuel_doubles_gravity_before_clamping() {
        assert_eq!(landing_fuel(0), 0);
        assert_eq!(landing_fuel(99), 198);
        assert_eq!(landing_fuel(150), 300);
        assert_eq!(landing_fuel(151), 300);
        assert_eq!(landing_fuel(32768), 0);
    }
    #[test]
    fn cursor_wraps_longitude_but_stops_at_poles() {
        assert_eq!(move_cursor((0, 0), -1, -1, 242), (964, 0));
        assert_eq!(move_cursor((964, 296), 1, 1, 242), (0, 296));
        assert_eq!(move_cursor((100, 100), 1, -1, 242), (104, 96));
    }
}
