//! Layout consumes only the visit RNG and story inputs.

use super::Generator;
use crate::planets::generate::special::Story;
use crate::planets::generate::*;
use uqm_engine::world::generation::{Body, SolarSys};

impl Generator {
    pub fn generate_planets(&self, system: &mut SolarSys<'_>, host: &dyn Story) -> bool {
        match self {
            Self::Spa => {
                system.layout(|rng, _table, size, color, planets| {
                    spa::generate_planets(rng, size, color, planets, host)
                });
                true
            }
            Self::Chmmr => {
                system.layout(|rng, table, size, color, planets| {
                    chmmr::generate_planets(rng, table, size, color, planets, host)
                });
                true
            }
            Self::Sol => {
                system.layout(|rng, _table, _size, _color, planets| {
                    sol::generate_planets(rng, planets)
                });
                true
            }
            _ => self.layout_ordinary(system),
        }
    }

    fn layout_ordinary(&self, system: &mut SolarSys<'_>) -> bool {
        let star = system.star_index();
        system.layout(|rng, table, size, color, planets| match self {
            Self::Colony => colony::generate_planets(rng, size, color, planets),
            Self::Yehat => yehat::generate_planets(rng, table, size, color, planets),
            Self::Utw => utw::generate_planets(rng, table, size, color, planets, star),
            Self::Pet => pet::generate_planets(rng, table, size, color, planets),
            Self::Dru => dru::generate_planets(rng, table, size, color, planets),
            Self::Syreen => syreen::generate_planets(rng, table, size, color, planets),
            Self::Andro => andro::generate_planets(rng, table, size, color, planets),
            Self::Thrad => thrad::generate_planets(rng, table, size, color, planets, star),
            Self::Orz => orz::generate_planets(rng, table, size, color, planets, star),
            Self::Myc => myc::generate_planets(rng, table, size, color, planets),
            Self::Ilw => ilw::generate_planets(rng, table, size, color, planets),
            Self::Sup => sup::generate_planets(rng, table, size, color, planets),
            Self::Slylandro => slylandro::generate_planets(rng, table, size, color, planets),
            Self::Rainbow => rainbow::generate_planets(rng, table, size, color, planets),
            Self::Pku => pku::generate_planets(rng, table, size, color, planets),
            Self::Sam => sam::generate_planets(rng, table, size, color, planets),
            Self::Vux => vux::generate_planets(rng, table, size, color, star, planets),
            Self::Burv => burv::generate_planets(rng, table, size, color, planets),
            Self::Shof => shof::generate_planets(rng, size, color, planets),
            Self::Zoq => zoq::generate_planets(rng, table, size, color, planets),
            Self::Trap => trap::generate_planets(rng, table, size, color, planets),
            _ => default::generate_planets(rng, table, size, color, planets),
        });
        true
    }

    pub fn generate_moons(&self, system: &mut SolarSys<'_>, planet: u8, _host: &dyn Story) -> bool {
        match self {
            Self::Spa => {
                system.layout_moons(planet, |rng, size, color, parent, moons| {
                    spa::generate_moons(rng, size, color, planet, parent.num_planets, moons)
                });
                true
            }
            Self::Chmmr => system.layout_moons(planet, |rng, size, color, parent, moons| {
                chmmr::generate_moons(
                    rng,
                    size,
                    color,
                    parent.num_planets,
                    moons,
                    Body::Planet(planet),
                )
            }),
            Self::Syreen => system.layout_moons(planet, |rng, size, color, parent, moons| {
                syreen::generate_moons(
                    rng,
                    size,
                    color,
                    parent.num_planets,
                    moons,
                    Body::Planet(planet),
                )
            }),
            Self::Sol => {
                system.layout_moons(planet, |rng, size, color, parent, moons| {
                    sol::generate_moons(rng, size, color, planet, parent.num_planets, moons)
                });
                true
            }
            Self::Sam => {
                system.layout_moons(planet, |rng, size, color, parent, moons| {
                    sam::generate_moons(rng, size, color, planet, parent.num_planets, moons)
                });
                true
            }
            Self::Burv => system.layout_moons(planet, |rng, size, color, parent, moons| {
                burv::generate_moons(
                    rng,
                    size,
                    color,
                    parent.num_planets,
                    moons,
                    Body::Planet(planet),
                )
            }),
            _ => {
                system.layout_moons(planet, |rng, size, color, parent, moons| {
                    default::generate_moons(
                        rng,
                        size,
                        color,
                        parent.num_planets,
                        &mut moons[..usize::from(parent.num_planets)],
                    );
                });
                true
            }
        }
    }
}
