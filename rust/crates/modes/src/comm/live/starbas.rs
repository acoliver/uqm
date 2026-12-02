use crate::comm::host::Host;
use crate::comm::races::starbas::*;
use crate::comm::Comm;
use uqm_engine::battle::Cx;
fn run(comm: &mut Comm, cx: &mut Cx<'_>, f: impl FnOnce(&mut Dialogue<'_, Host<'_, '_, Handler>>)) {
    let mut session = comm.race_scratch.starbas.take().unwrap_or_default();
    {
        let mut api = Host::new(comm, cx);
        f(&mut Dialogue {
            api: &mut api,
            session: &mut session,
        });
    }
    comm.race_scratch.starbas = Some(session);
}

pub(crate) fn respond(comm: &mut Comm, cx: &mut Cx<'_>, handler: Handler, phrase: u16) {
    run(comm, cx, |dialogue| dialogue.handle(handler, phrase));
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

        use crate::planets::cargo::draw_cargo;

        use crate::planets::cargo::show_capacity;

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
            fn mineral_amount(&self, category: usize) -> u16 {
                self.cx.world.data.flagship.element_amounts[category]
            }
            fn mineral_worth(&self, category: usize) -> u8 {
                self.cx.world.data.game.element_worth[category]
            }
            fn remove_minerals(&mut self, category: usize, amount: u16) {
                let cx = &mut *self.cx;
                cx.world.data.flagship.element_amounts[category] -= amount;
                cx.world.data.flagship.total_element_mass -= amount;
            }
            fn draw_cargo(&mut self, old: u8, new: u8) {
                let cx = &*self.cx;
                draw_cargo(cx.kernel, cx.world, old, new);
            }
            fn show_capacity(&mut self) {
                let cx = &*self.cx;
                show_capacity(cx.kernel, cx.world);
            }
            fn clear_display(&mut self) {
                let cx = &mut *self.cx;
                let dimensions = cx.screen_dimensions();
                crate::ui::sis::clear_sis_rect(cx.kernel, cx.world, dimensions, 1 << 3)
            }
            fn now(&mut self) -> u32 {
                self.cx.kernel.input_runtime().input().now().0
            }
            fn sleep(&mut self, ticks: u32) {
                let runtime = self.cx.kernel.input_runtime();
                runtime.sleep(self.cx, ticks);
            }
            fn sleep_until(&mut self, time: u32) {
                let runtime = self.cx.kernel.input_runtime();
                runtime.sleep_until(self.cx, time);
            }
            fn task_switch(&mut self) {
                let runtime = self.cx.kernel.input_runtime();
                runtime.yield_task(self.cx);
            }
            fn skip_sale(&mut self) -> bool {
                let runtime = self.cx.kernel.input_runtime();
                let input = runtime.input();
                let cx = &mut *self.cx;
                runtime.update(cx);
                let pressed = input.current().any_button_pressed();
                pressed || cx.world.activity() & (1 << 14) != 0
            }
        }
    }
}
