use crate::comm::host::Host;
use crate::comm::races::rebel::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut a = Host::new(comm, cx);
    f(&mut Dialogue { api: &mut a })
}
pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase as i32));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro())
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

    use crate::comm::races::rebel::api::*;

    impl RebelApi for crate::comm::host::Host<'_, '_, Handler> {
        fn date(&self) -> Date {
            let cx = &*self.cx;
            let clock = &cx.world.clock.phase;
            Date {
                year: clock.year_index,
                month: clock.month_index,
                day: clock.day_index,
            }
        }
    }
}
