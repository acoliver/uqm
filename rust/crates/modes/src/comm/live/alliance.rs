use crate::comm::host::Host;
use crate::comm::races::alliance::*;

use uqm_engine::world::fleet::set_race_allied;

use uqm_engine::world::fleet::start_sphere_tracking;

impl<H: Into<crate::comm::lifecycle::Handler>> AllianceApi<H> for Host<'_, '_, H> {
    fn set_allied(&mut self, race: u16, allied: bool) {
        set_race_allied(self.cx.world, race, u32::from(allied));
    }
    fn track(&mut self, race: u16) {
        start_sphere_tracking(self.cx.world, race);
    }
    fn event(&mut self, kind: i32, month: u16, day: u16, year: u16, selector: u8) {
        crate::navigation::events::add_event(self.cx, kind as u32, month, day, year, selector);
    }
}
