use crate::comm::host::Host;
use crate::comm::races::spahome::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut api = Host::new(comm, cx);
    f(&mut Dialogue { api: &mut api });
}
pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase as i32));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.post());
}
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    _desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    run(comm, cx, |s| s.initialize());
}

mod api {

    use super::Handler;

    use crate::comm::races::spahome::api::*;

    impl SpahomeApi for crate::comm::host::Host<'_, '_, Handler> {
        fn have_spathi_escort(&self) -> bool {
            uqm_engine::world::fleet::count_escort_ships(
                self.cx.world,
                u16::from(uqm_engine::species::ship::SPATHI_SHIP),
            ) != 0
        }
    }
}
