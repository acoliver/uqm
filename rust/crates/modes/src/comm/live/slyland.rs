use crate::comm::host::Host;
use crate::comm::races::slyland::*;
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
    run(comm, cx, |dialogue| dialogue.intro());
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

    use crate::comm::races::slyland::api::*;

    mod live {
        use super::*;
        use crate::comm::host::Host;

        // Like the original response references, these belong to the game thread.

        use crate::comm::commglue_abi::runtime::npc_number;

        impl SlylandApi for Host<'_, '_, Handler> {
            fn choices(&self) -> [u16; 5] {
                self.comm.race_scratch.slyland_choices
            }
            fn remember_choices(&mut self, choices: [u16; 5]) {
                self.comm.race_scratch.slyland_choices = choices;
            }
            fn position(&self) -> (i32, i32, i32, i32) {
                let cx = &*self.cx;
                let (width, height) = cx.screen_dimensions();
                (
                    cx.world.data.flagship.log_x,
                    cx.world.data.flagship.log_y,
                    width,
                    height,
                )
            }
            fn splice(&mut self, phrase: u32) {
                let comm = &mut *self.comm;
                let phrase = u16::try_from(phrase).expect("authored probe phrase out of range");
                if let Some(id) = crate::comm::races::script::PhraseId::new(phrase) {
                    crate::comm::ffi::splice_phrase(comm, id);
                }
            }
            fn number(&mut self, number: i32, padded: bool) {
                let comm = &mut *self.comm;
                npc_number(comm, number, padded);
            }
        }
    }
}
