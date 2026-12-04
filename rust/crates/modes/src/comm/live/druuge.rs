use crate::comm::host::Host;
use crate::comm::races::druuge::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut session = comm.race_scratch.druuge.take().unwrap_or_default();
    {
        let mut api = Host::new(comm, cx);
        f(&mut Dialogue {
            api: &mut api,
            session: &mut session,
        });
    }
    comm.race_scratch.druuge = Some(session);
}

pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.post_druuge_enc());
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
    use crate::comm::locdata::CSisState;
    use crate::comm::races::druuge::api::*;

    impl DruugeApi for crate::comm::host::Host<'_, '_, Handler> {
        fn ship(&self) -> CSisState {
            self.cx.world.data.flagship
        }
        fn has_escorts(&self) -> bool {
            self.cx.world.built_ships_ref().head().is_some()
        }
        fn crew_cost(&self) -> u8 {
            self.cx.world.data.game.crew_cost
        }
        fn set_crew_cost(&mut self, value: u8) {
            self.cx.world.data.game.crew_cost = value;
        }
        fn number(&mut self, value: i32) {
            let comm = &mut *self.comm;
            crate::comm::commglue_abi::runtime::npc_number(comm, value, false);
        }
    }
}
