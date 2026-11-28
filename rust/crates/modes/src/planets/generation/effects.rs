//! Ordered effects borrow the concrete visit owner for their duration.

use super::Generator;
use crate::planets::generate::host::PlanetSite;
use crate::planets::generate::*;
use crate::planets::solarsys::site::Site;
use uqm_engine::world::generation::{Body, SolarSys};

impl Generator {
    pub fn init_npcs(&self, system: &mut SolarSys<'_>, host: &mut Site<'_, '_, '_>) -> bool {
        match self {
            Self::Colony => colony::init_npcs(host),
            Self::Melnorme => {
                let star = system.star_index();
                melnorme::init_npcs(star, host)
            }
            Self::Utw => {
                let star = system.star_index();
                utw::init_npcs(star, host)
            }
            Self::Sol => sol::init_npcs(host),
            Self::Sam => sam::init_npcs(host),
            Self::Shof => shof::init_npcs(host),
            Self::Zfpscout => zfpscout::init_npcs(host),
            Self::Zoq => zoq::init_npcs(host),
            _ => default::init_npcs(host),
        }
    }

    pub fn reinit_npcs(&self, _system: &mut SolarSys<'_>, host: &mut Site<'_, '_, '_>) -> bool {
        match self {
            Self::Sol => sol::reinit_npcs(host),
            Self::Sam => sam::reinit_npcs(host),
            Self::Shof => shof::reinit_npcs(host),
            Self::Zfpscout => zfpscout::reinit_npcs(host),
            _ => default::reinit_npcs(host),
        }
    }

    pub fn uninit_npcs(&self, _system: &mut SolarSys<'_>, host: &mut Site<'_, '_, '_>) -> bool {
        match self {
            Self::Shof => shof::uninit_npcs(host),
            _ => default::uninit_npcs(host),
        }
    }

    pub fn generate_name(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        host: &mut Site<'_, '_, '_>,
    ) -> bool {
        match self {
            Self::Sol => sol::generate_name(
                host,
                body.planet() as u16,
                system.planet_data_index(body.planet()),
            ),
            _ => default::generate_name(host, body.planet() as u16, system.body_data_index(body)),
        }
    }

    pub fn generate_orbital(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        host: &mut Site<'_, '_, '_>,
    ) -> bool {
        match self {
            Self::Spa => spa::generate_orbital(system, body, host),
            Self::Chmmr => chmmr::generate_orbital(system, body, host),
            Self::Sol => sol::orbital::generate_orbital(system, body, host),
            _ => self.visit_other_orbit(system, body, host),
        }
    }

    fn visit_other_orbit(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        host: &mut Site<'_, '_, '_>,
    ) -> bool {
        match self {
            Self::Colony => colony::generate_orbital(system, body, host),
            Self::Wreck => wreck::generate_orbital(system, body, host),
            Self::Yehat => yehat::generate_orbital(system, body, host),
            Self::Utw => utw::generate_orbital(system, body, system.star_index(), host),
            Self::Pet => pet::generate_orbital(system, body, host),
            Self::Dru => dru::generate_orbital(system, body, host),
            Self::Syreen => syreen::generate_orbital(system, body, host),
            Self::Andro => andro::generate_orbital(system, body, host),
            Self::Thrad => thrad::generate_orbital(system, body, system.star_index(), host),
            Self::Orz => orz::generate_orbital(system, body, system.star_index(), host),
            Self::Myc => myc::generate_orbital(system, body, system.star_index(), host),
            Self::Ilw => ilw::generate_orbital(system, body, host),
            Self::Sup => sup::generate_orbital(system, body, host),
            Self::Slylandro => slylandro::generate_orbital(system, body, host),
            Self::Rainbow => rainbow::generate_orbital(system, body, host.rainbow_ordinal(), host),
            Self::Pku => pku::generate_orbital(system, body, host),
            Self::Sam => sam::generate_orbital(system, body, host),
            Self::Vux => vux::generate_orbital(system, body, system.star_index(), host),
            Self::Burv => burv::generate_orbital(system, body, host),
            Self::Vault => vault::generate_orbital(system, body, host),
            Self::Zoq => zoq::generate_orbital(system, body, host),
            Self::Trap => trap::generate_orbital(system, body, host),
            _ => {
                special::with_orbit(system, body, |orbit| orbit.analyse());
                host.load_planet(system, body);
                true
            }
        }
    }

    pub fn pickup_minerals(
        &self,
        _system: &mut SolarSys<'_>,
        _body: Body,
        _node: u16,
        _host: &mut Site<'_, '_, '_>,
    ) -> bool {
        default::pickup_minerals()
    }

    pub fn pickup_energy(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        node: u16,
        host: &mut Site<'_, '_, '_>,
    ) -> bool {
        match self {
            Self::Spa => spa::pickup_energy(system, body, node, host),
            Self::Wreck => wreck::pickup_energy(system, body, node, host),
            Self::Yehat => yehat::pickup_energy(system, body, host),
            Self::Utw => utw::pickup_energy(system, system.star_index(), body, node, host),
            Self::Pet => pet::pickup_energy(system, body, host),
            Self::Dru => dru::pickup_energy(system, body, host),
            Self::Andro => andro::pickup_energy(system, body, node, host),
            Self::Thrad => thrad::pickup_energy(system, system.star_index(), body, node, host),
            Self::Orz => orz::pickup_energy(system, system.star_index(), body, node, host),
            Self::Sol => sol::pickup_energy(system, body, node, host),
            Self::Myc => myc::pickup_energy(system, system.star_index(), body, node, host),
            Self::Ilw => ilw::pickup_energy(system, body, host),
            Self::Sup => sup::pickup_energy(system, body, host),
            Self::Pku => pku::pickup_energy(system, body, host),
            Self::Vux => vux::pickup_energy(system, system.star_index(), body, node, host),
            Self::Burv => burv::pickup_energy(system, body, node, host),
            Self::Vault => vault::pickup_energy(system, body, node, host),
            Self::Zoq => zoq::pickup_energy(system, body, host),
            _ => default::pickup_energy(),
        }
    }

    pub fn pickup_life(
        &self,
        system: &mut SolarSys<'_>,
        body: Body,
        node: u16,
        host: &mut Site<'_, '_, '_>,
    ) -> bool {
        match self {
            Self::Spa => spa::pickup_life(body, system.planet_info().scan_retrieve_mask[2], host),
            Self::Vux => vux::pickup_life(system, system.star_index(), body, node, host),
            _ => default::pickup_life(),
        }
    }
}
