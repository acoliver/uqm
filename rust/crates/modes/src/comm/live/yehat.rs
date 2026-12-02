use crate::comm::host::Host;
use crate::comm::races::yehat::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;

fn run(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    f: impl FnOnce(&mut dialogue::Dialogue<'_, Host<'_, '_, Handler>>),
) {
    let mut api = Host::new(comm, cx);
    f(&mut dialogue::Dialogue { api: &mut api });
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
    use super::*;

    use super::Handler;
    use crate::comm::races::yehat::api::*;

    impl YehatApi for Host<'_, '_, Handler> {
        fn have_shofixti_escort(&self) -> bool {
            uqm_engine::world::fleet::count_escort_ships(
                self.cx.world,
                u16::from(uqm_engine::species::ship::SHOFIXTI_SHIP),
            ) != 0
        }
        fn random_bit(&mut self) -> u8 {
            (self.cx.random() & 1) as u8
        }
        fn schedule_rebel_event(&mut self) {
            crate::navigation::events::add_event(self.cx, 1, 0, 0, 0, 15);
        }
    }
}
