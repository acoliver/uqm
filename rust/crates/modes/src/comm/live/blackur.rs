use crate::comm::host::Host;
use crate::comm::races::blackur::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut a = Host::new(comm, cx);
    f(&mut Dialogue { api: &mut a });
}
pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase as i32));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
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
    use crate::comm::races::blackur::api::*;

    use uqm_engine::StoryKey;

    impl BlackurApi for crate::comm::host::Host<'_, '_, Handler> {
        fn battle_group(&self, key: StoryKey) -> (u32, u32) {
            let cx = &*self.cx;
            let offset = cx
                .world
                .story
                .as_ref()
                .unwrap_or_else(|| panic!("conversation requires story"))
                .word(key.word());
            (cx.world.data.game.battle_group_ref, offset)
        }
    }
}
