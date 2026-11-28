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
        match self {
            Self::Colony => {
                system.layout(|rng, _table, size, color, planets| {
                    colony::generate_planets(rng, size, color, planets)
                });
                true
            }
            Self::Yehat => {
                system.layout(|rng, table, size, color, planets| {
                    yehat::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Utw => {
                let star = system.star_index();
                system.layout(|rng, table, size, color, planets| {
                    utw::generate_planets(rng, table, size, color, planets, star)
                });
                true
            }
            Self::Pet => {
                system.layout(|rng, table, size, color, planets| {
                    pet::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Dru => {
                system.layout(|rng, table, size, color, planets| {
                    dru::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Syreen => {
                system.layout(|rng, table, size, color, planets| {
                    syreen::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Andro => {
                system.layout(|rng, table, size, color, planets| {
                    andro::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Thrad => {
                let star = system.star_index();
                system.layout(|rng, table, size, color, planets| {
                    thrad::generate_planets(rng, table, size, color, planets, star)
                });
                true
            }
            Self::Orz => {
                let star = system.star_index();
                system.layout(|rng, table, size, color, planets| {
                    orz::generate_planets(rng, table, size, color, planets, star)
                });
                true
            }
            Self::Myc => {
                system.layout(|rng, table, size, color, planets| {
                    myc::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Ilw => {
                system.layout(|rng, table, size, color, planets| {
                    ilw::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Sup => {
                system.layout(|rng, table, size, color, planets| {
                    sup::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Slylandro => {
                system.layout(|rng, table, size, color, planets| {
                    slylandro::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Rainbow => {
                system.layout(|rng, table, size, color, planets| {
                    rainbow::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Pku => {
                system.layout(|rng, table, size, color, planets| {
                    pku::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Sam => {
                system.layout(|rng, table, size, color, planets| {
                    sam::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Vux => {
                let star = system.star_index();
                system.layout(|rng, table, size, color, planets| {
                    vux::generate_planets(rng, table, size, color, star, planets)
                });
                true
            }
            Self::Burv => {
                system.layout(|rng, table, size, color, planets| {
                    burv::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Shof => {
                system.layout(|rng, _table, size, color, planets| {
                    shof::generate_planets(rng, size, color, planets)
                });
                true
            }
            Self::Zoq => {
                system.layout(|rng, table, size, color, planets| {
                    zoq::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            Self::Trap => {
                system.layout(|rng, table, size, color, planets| {
                    trap::generate_planets(rng, table, size, color, planets)
                });
                true
            }
            _ => {
                system.layout(|rng, table, size, color, planets| {
                    default::generate_planets(rng, table, size, color, planets)
                });
                true
            }
        }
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
