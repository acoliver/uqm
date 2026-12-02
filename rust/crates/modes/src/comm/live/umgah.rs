use crate::comm::host::Host;
use crate::comm::races::umgah::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut api = Host::new(comm, cx);
    f(&mut Dialogue { api: &mut api });
}
pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| {
        dialogue.handle(handler, i32::from(phrase))
    });
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.post_umgah_enc());
}
/// Initialize the encounter on the game thread.
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    _desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    run(comm, cx, |s| s.initialize());
}

mod api {

    use super::Handler;

    use crate::comm::races::umgah::api::*;

    impl UmgahApi for crate::comm::host::Host<'_, '_, Handler> {
        fn add_biomass(&mut self, amount: u16) {
            let cx = &mut *self.cx;
            let sis = &mut cx.world.data.flagship;
            sis.total_bio_mass = sis.total_bio_mass.wrapping_add(amount);
        }
    }
}
