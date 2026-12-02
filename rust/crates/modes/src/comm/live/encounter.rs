use crate::comm::host::Host;
use crate::comm::races::encounter::*;

use uqm_engine::world::fleet;

impl<H: Into<crate::comm::lifecycle::Handler>> EncounterApi<H> for Host<'_, '_, H> {
    fn segue(&mut self, segue: u32) {
        crate::comm::commglue_abi::set_segue(self.comm, self.cx, segue);
    }
    fn get_segue(&self) -> u32 {
        crate::comm::commglue_abi::get_segue(self.cx)
    }
    fn activity(&self) -> u16 {
        self.cx.world.activity()
    }
    fn alliance(&self, race: u16) -> u16 {
        fleet::check_alliance(self.cx.world, race)
    }
    fn escort_feasibility(&self, race: u16) -> u16 {
        fleet::escort_feasibility(self.cx.world, race)
    }
    fn add_escorts(&mut self, race: u16, count: i16) {
        let added = fleet::add_escort_ships(self.cx.world, race, count);
        if added.is_some() {
            // SAFETY: the campaign borrow ends before the game-thread display refresh.
            {
                let cx = &mut *self.cx;
                crate::ui::sis::delta_sis_gauges(cx.kernel, cx.world, 32767, 32767, 32767)
            };
        }
    }
    fn fwiffo_crew(&mut self) {
        use uqm_content::ships::queue::{NAME_OFFSET, NUM_CAPTAINS_NAMES};
        fleet::set_escort_crew(self.cx.world, 6, 1, NAME_OFFSET + NUM_CAPTAINS_NAMES);
    }
    fn advance_ilwrath(&mut self) {
        crate::navigation::events::add_event(self.cx, 1, 0, 0, 0, 12);
    }
}
