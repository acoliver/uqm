//! Effects available to system generators, supplied by the solar-system mode.

use uqm_engine::world::generation::{Body, ReportDisposition, SolarSys};

pub trait PlanetSite {
    fn rainbow_ordinal(&self) -> u8;
    fn load_planet(&mut self, system: &mut SolarSys<'_>, body: Body);
    fn load_earth_planet(&mut self, system: &mut SolarSys<'_>, body: Body);
}

pub trait ReportSite {
    fn report(&mut self, system: &mut SolarSys<'_>, disposition: ReportDisposition) -> bool;
}
