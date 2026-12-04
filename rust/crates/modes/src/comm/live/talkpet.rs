use crate::comm::host::Host;
use crate::comm::races::talkpet::*;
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
    run(comm, cx, |s| s.post_talkpet_enc());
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

    use crate::comm::races::talkpet::api::*;

    impl TalkpetApi for crate::comm::host::Host<'_, '_, Handler> {
        fn flags(&self) -> u8 {
            self.cx.world.data.game.glob_flags
        }
        fn npc_ships(&self) -> bool {
            self.cx.world.npc_built_ships_ref().head().is_some()
        }
        fn umgah_alive(&mut self) -> bool {
            uqm_engine::world::fleet::start_sphere_tracking(
                self.cx.world,
                uqm_engine::species::ship::UMGAH_SHIP as u16,
            ) != 0
        }
        fn strobe(&mut self) {
            self.comm.set_ambient_animation(16, true);
        }
    }
}
