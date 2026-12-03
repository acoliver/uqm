use crate::comm::host::Host;
use crate::comm::races::starbas::*;
use crate::comm::Comm;
use uqm_engine::{battle::Cx, observe::Io};

mod sale;
fn run<R>(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>) -> R,
) -> R {
    let mut session = comm.race_scratch.starbas.take().unwrap_or_default();
    let result = {
        let mut api = Host::new(comm, cx);
        f(&mut Dialogue {
            api: &mut api,
            session: &mut session,
        })
    };
    comm.race_scratch.starbas = Some(session);
    result
}

pub(crate) fn respond(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    handler: Handler,
    phrase: u16,
) {
    match run(comm, cx, |dialogue| dialogue.handle(handler, phrase)) {
        Response::Complete => {}
        Response::SellMinerals => {
            if let Some(total) = sale::run(cx, io) {
                run(comm, cx, |dialogue| {
                    dialogue.finish_mineral_sale(phrase, total)
                });
            }
        }
    }
}

pub(crate) fn intro(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.intro());
}
pub(crate) fn post(comm: &mut Comm, cx: &mut Cx<'_>) {
    run(comm, cx, |s| s.post_starbase_enc());
}
/// Initialize the encounter descriptor and initial battle segue.
pub(crate) fn initialize(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    _desc: &mut crate::comm::races::descriptor::CommDescriptor,
) {
    run(comm, cx, |s| s.initialize());
}

mod api {

    use super::Handler;
    use crate::comm::races::starbas::api::*;

    mod live {
        use super::*;
        use crate::comm::host::Host;

        use uqm_engine::world::fleet::escorts_worth;

        impl StarbaseApi for Host<'_, '_, Handler> {
            fn date(&self) -> Date {
                let cx = &*self.cx;
                let clock = &cx.world.clock.phase;
                Date {
                    year: clock.year_index,
                    month: clock.month_index,
                    day: clock.day_index,
                }
            }
            fn ship(&self) -> Ship {
                let cx = &*self.cx;
                let sis = &cx.world.data.flagship;
                Ship {
                    drives: sis.drive_slots,
                    jets: sis.jet_slots,
                    modules: sis.module_slots,
                    crew: sis.crew_enlisted,
                    fuel: sis.fuel_on_board,
                    landers: sis.num_landers,
                    units: sis.res_units,
                    mineral_mass: sis.total_element_mass,
                }
            }
            fn escorts_worth(&self) -> u16 {
                escorts_worth(self.cx.world)
            }
            fn using_speech(&self) -> bool {
                self.cx.kernel.using_speech != 0
            }
            fn random(&mut self) -> u32 {
                self.cx.random()
            }
            fn talking_animation(&mut self, enabled: bool) {
                self.comm.set_talking_animation(enabled);
            }
        }
    }
}
