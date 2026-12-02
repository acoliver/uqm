use crate::comm::host::Host;
use crate::comm::races::zoqfot::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;

fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut api = Host::new(comm, cx);
    f(&mut Dialogue { api: &mut api });
}
pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase));
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
/// Initialize the encounter on the game thread.
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    run(comm, cx, |s| s.initialize(desc));
}

/// The phrase callback that makes `speaker` the talking head when the
/// track player reaches the line.
pub(super) fn speaker_callback(speaker: crate::comm::races::zoqfot::api::Speaker) -> fn(&mut Comm) {
    use crate::comm::races::zoqfot::api::{select_speaker, Speaker};
    fn select(comm: &mut Comm, speaker: Speaker) {
        select_speaker(
            &mut comm.data.definition,
            &mut comm.race_scratch.last_alien,
            speaker,
        );
    }
    match speaker {
        Speaker::Zoq => |comm| select(comm, Speaker::Zoq),
        Speaker::Pik => |comm| select(comm, Speaker::Pik),
    }
}

mod api {
    use super::*;

    use crate::comm::races::zoqfot::api::*;

    mod live {
        use super::*;
        use crate::comm::host::Host;
        use crate::comm::races::script::DialogueHost;
        impl ZoqApi for Host<'_, '_, Handler> {
            fn speak(&mut self, phrase: u16, speaker: Speaker) {
                let comm = &mut *self.comm;

                crate::comm::ffi::npc_phrase(
                    comm,
                    crate::comm::races::script::TextFragment::phrase(phrase),
                    Some(super::super::speaker_callback(speaker)),
                );
            }
            fn begin_talk(&mut self, track: u16) {
                {
                    let comm = &mut *self.comm;
                    comm.race_scratch.last_alien = 1;
                    super::super::speaker_callback(Speaker::Zoq)(comm);
                }
                self.talk_segue(track);
            }
            fn date(&self) -> (i16, u8) {
                let cx = &*self.cx;
                let clock = &cx.world.clock.phase;
                (clock.year_index as i16, clock.month_index)
            }
        }
    }
}
