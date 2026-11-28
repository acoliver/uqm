//! Node generation consumes only the selected body scan stream and story inputs.

use super::Generator;
use crate::planets::generate::special::Story;
use crate::planets::generate::*;
use uqm_engine::world::{
    generation::{Body, SolarSys},
    planet::NodeInfo,
};

impl Generator {
    pub fn generate_minerals(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        node: u16,
        info: &mut NodeInfo,
        _host: &dyn Story,
    ) -> u16 {
        system.scan(body, |rng, sys, frame| {
            default::generate_minerals(rng, sys, frame, node, info)
        })
    }

    pub fn generate_energy(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        node: u16,
        info: &mut NodeInfo,
        host: &dyn Story,
    ) -> u16 {
        match self {
            Self::Spa => system.scan(body, |rng, sys, _frame| {
                spa::generate_energy(rng, sys, body, node, info, host)
            }),
            Self::Wreck => system.scan(body, |rng, sys, _frame| {
                wreck::generate_energy(rng, sys, body, node, info)
            }),
            Self::Yehat => system.scan(body, |rng, sys, _frame| {
                yehat::generate_energy(rng, sys, body, node, info)
            }),
            Self::Utw => {
                let star = system.star_index();
                system.scan(body, |rng, sys, _frame| {
                    utw::generate_energy(rng, sys, star, body, node, info, host)
                })
            }
            Self::Pet => system.scan(body, |rng, sys, _frame| {
                pet::generate_energy(rng, sys, body, node, info)
            }),
            Self::Dru => system.scan(body, |rng, sys, _frame| {
                dru::generate_energy(rng, sys, body, node, info)
            }),
            Self::Andro => system.scan(body, |rng, sys, _frame| {
                andro::generate_energy(rng, sys, body, node, info)
            }),
            Self::Thrad => {
                let star = system.star_index();
                system.scan(body, |rng, sys, _frame| {
                    thrad::generate_energy(rng, sys, star, body, node, info, host)
                })
            }
            Self::Orz => {
                let star = system.star_index();
                system.scan(body, |rng, sys, _frame| {
                    orz::generate_energy(rng, sys, star, body, node, info, host)
                })
            }
            Self::Sol => sol::generate_energy(body, Some(info), host),
            Self::Myc => {
                let context = myc::EnergyContext {
                    star_index: system.star_index(),
                    report_loaded: system.report.current().is_some(),
                };
                system.scan(body, |rng, sys, _frame| {
                    myc::generate_energy(rng, sys, context, body, node, info, host)
                })
            }
            Self::Ilw => system.scan(body, |rng, sys, _frame| {
                ilw::generate_energy(rng, sys, body, node, info)
            }),
            Self::Sup => system.scan(body, |rng, sys, _frame| {
                sup::generate_energy(rng, sys, body, node, info)
            }),
            Self::Pku => system.scan(body, |rng, sys, _frame| {
                pku::generate_energy(rng, sys, body, node, info)
            }),
            Self::Vux => {
                let star = system.star_index();
                system.scan(body, |rng, sys, _frame| {
                    vux::generate_energy(rng, sys, star, body, node, info, host)
                })
            }
            Self::Burv => system.scan(body, |rng, sys, _frame| {
                burv::generate_energy(rng, sys, body, node, info, host)
            }),
            Self::Vault => system.scan(body, |rng, sys, _frame| {
                vault::generate_energy(rng, sys, body, node, info)
            }),
            Self::Zoq => system.scan(body, |rng, sys, _frame| {
                zoq::generate_energy(rng, sys, body, node, info)
            }),
            _ => default::generate_energy(),
        }
    }

    pub fn generate_life(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        node: u16,
        info: &mut NodeInfo,
        _host: &dyn Story,
    ) -> u16 {
        match self {
            Self::Spa => system.scan(body, |rng, sys, _frame| {
                spa::generate_life(rng, sys, body, node, info)
            }),
            Self::Sol => system.scan(body, |rng, sys, _frame| {
                sol::generate_life(rng, sys, body, node, info)
            }),
            Self::Myc => myc::generate_life(),
            Self::Vux => {
                let star = system.star_index();
                system.scan(body, |rng, sys, frame| {
                    vux::generate_life(rng, sys, frame, star, body, node, info)
                })
            }
            _ => system.scan(body, |rng, sys, frame| {
                default::generate_life(rng, sys, frame, node, info)
            }),
        }
    }
}
