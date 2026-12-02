use crate::comm::host::Host;
use crate::comm::races::spathi::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut session = comm.race_scratch.spathi.take().unwrap_or_default();
    {
        let mut api = Host::new(comm, cx);
        f(&mut Dialogue {
            api: &mut api,
            session: &mut session,
        });
    }
    comm.race_scratch.spathi = Some(session);
}

pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.post_spathi_enc());
}
/// Initialize the encounter descriptor and initial battle segue.
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    run(comm, cx, |s| s.initialize(desc));
}
