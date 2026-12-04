use crate::comm::host::Host;
use crate::comm::races::urquan::*;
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
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |dialogue| dialogue.post());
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

    use crate::comm::races::urquan::api::*;
    use uqm_engine::StoryKey;

    impl UrquanApi for crate::comm::host::Host<'_, '_, Handler> {
        fn group_battle(&self, state_key: StoryKey) -> bool {
            let cx = &*self.cx;
            let offset = cx
                .world
                .story
                .as_ref()
                .unwrap_or_else(|| panic!("conversation requires story"))
                .word(state_key.word());
            let group = cx.world.data.game.battle_group_ref;
            group != 0 && group == offset
        }

        fn intro_mode(&mut self, mode: i32, duration: u32) {
            self.comm
                .set_intro_transition(crate::comm::CommIntroMode::from(mode as u32), duration);
        }
    }
}
