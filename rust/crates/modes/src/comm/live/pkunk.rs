use crate::comm::host::Host;
use crate::comm::races::pkunk::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut api = Host::new(comm, cx);
    f(&mut Dialogue { api: &mut api });
}
pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.post_pkunk_enc());
}
/// Initialize this encounter on the game thread.
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    _desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    run(comm, cx, |s| s.initialize());
}

mod api {

    use super::Handler;

    use crate::comm::races::pkunk::api::*;

    impl PkunkApi for crate::comm::host::Host<'_, '_, Handler> {
        fn date(&self) -> (u16, u16, u16) {
            let owner = &*self.cx;
            let date = &owner.world.clock.phase;
            (
                date.year_index,
                u16::from(date.month_index),
                u16::from(date.day_index),
            )
        }
        fn gift_ships(&mut self) -> u16 {
            use uqm_engine::world::fleet;
            let added = fleet::add_escort_ships(
                self.cx.world,
                uqm_engine::species::ship::PKUNK_SHIP as u16,
                4,
            );
            match added {
                Some(count) => {
                    // SAFETY: the campaign borrow ends before the game-thread display refresh.
                    {
                        let cx = &mut *self.cx;
                        crate::ui::sis::delta_sis_gauges(cx.kernel, cx.world, 32767, 32767, 32767)
                    };
                    count
                }
                None => 0,
            }
        }
    }
}
