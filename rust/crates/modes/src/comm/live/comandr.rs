use crate::comm::host::Host;
use crate::comm::races::comandr::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;

fn api<'a, 'b>(
    comm: &'a mut Comm,
    cx: &'a mut uqm_engine::battle::Cx<'b>,
) -> Host<'a, 'b, Handler> {
    Host::new(comm, cx)
}

pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    Commander(&mut api(comm, cx)).handle(handler, phrase);
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    Commander(&mut api(comm, cx)).intro();
}

/// Initialize the selected Commander script after content configuration.
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    _desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    // The first pass configures only content; the selected pass sets the segue.
    api(comm, cx).set(StoryKey::BATTLE_SEGUE, 0);
    crate::comm::ffi::rust_set_segue(comm, 0);
}
