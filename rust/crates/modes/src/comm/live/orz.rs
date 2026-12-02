use crate::comm::host::Host;
use crate::comm::races::orz::*;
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
    run(comm, cx, |s| s.post_orz_enc());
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

    use crate::comm::races::orz::api::*;

    impl OrzApi for crate::comm::host::Host<'_, '_, Handler> {
        fn remove_escorts(&mut self, race: u16) {
            use uqm_engine::world::fleet;
            let remaining = fleet::remove_escort_ships(self.cx.world, race, u16::MAX);
            if remaining > 0 {
                // SAFETY: the campaign borrow ends before the game-thread display refresh.
                {
                    let cx = &mut *self.cx;
                    crate::ui::sis::delta_sis_gauges(cx.kernel, cx.world, 32767, 32767, 32767)
                };
            }
        }
        fn talking(&mut self, enabled: bool) {
            self.comm.set_talking_animation(enabled);
        }
    }
}
