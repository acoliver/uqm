//! The cargo display owns the deadlines and advances the sale on admitted input frames.

use crate::planets::cargo::{draw_cargo, show_capacity};
use crate::ui::sis::{clear_sis_rect, delta_sis_gauges, DRAW_SIS_DISPLAY};
use uqm_engine::{
    battle::Cx,
    input::{Frame, InputRuntime},
    observe::Io,
    time::counter_abi::ONE_SECOND,
    world::activity::activity_flags::CHECK_ABORT,
};

const HOLD: u32 = ONE_SECOND / 2;
const CATEGORY_HOLD: u32 = ONE_SECOND / 4;

#[derive(Clone, Copy)]
enum Phase {
    HighlightAt(u32),
    Sell,
    PresentUnit,
    NextCategoryAt(u32),
    CloseAt(u32),
    Complete,
}

struct Sale<'a> {
    runtime: &'a dyn InputRuntime,
    phase: Phase,
    category: u8,
    total: u16,
}

fn reached(now: u32, deadline: u32) -> bool {
    now.wrapping_sub(deadline) as i32 >= 0
}

impl Sale<'_> {
    fn amount(&self, cx: &Cx<'_>) -> u16 {
        cx.world.data.flagship.element_amounts[usize::from(self.category)]
    }

    fn worth(&self, cx: &Cx<'_>) -> u16 {
        u16::from(cx.world.data.game.element_worth[usize::from(self.category)])
    }

    fn remove(&self, cx: &mut Cx<'_>, amount: u16) {
        let ship = &mut cx.world.data.flagship;
        ship.element_amounts[usize::from(self.category)] -= amount;
        ship.total_element_mass -= amount;
    }

    fn credit(&self, cx: &mut Cx<'_>, amount: u16) {
        let ru = i32::from(amount) * i32::from(self.worth(cx));
        delta_sis_gauges(cx.kernel, cx.world, 0, 0, ru);
    }

    fn count_category(&mut self, cx: &Cx<'_>) {
        self.total = self
            .total
            .wrapping_add(self.amount(cx).wrapping_mul(self.worth(cx)));
    }

    // The active category was already counted. Skip transfers the remainder in
    // category order, without another highlight, capacity redraw or input check.
    fn skip(&mut self, cx: &mut Cx<'_>) {
        loop {
            let amount = self.amount(cx);
            if amount != 0 {
                self.remove(cx, amount);
                self.credit(cx, amount);
            }
            if self.category == 7 {
                break;
            }
            self.category += 1;
            self.count_category(cx);
        }
    }
}

impl Frame for Sale<'_> {
    fn handles_utility_abort(&self) -> bool {
        true
    }

    fn samples_controls_automatically(&self) -> bool {
        false
    }

    fn frame(&mut self, cx: &mut Cx<'_>, _: &mut Io<'_>) -> bool {
        let now = self.runtime.now();
        match self.phase {
            Phase::HighlightAt(deadline) if reached(now, deadline) => {
                draw_cargo(cx.kernel, cx.world, 0, 0);
                self.count_category(cx);
            }
            Phase::NextCategoryAt(deadline) if reached(now, deadline) => {
                if self.category == 7 {
                    self.phase = Phase::CloseAt(now.wrapping_add(HOLD));
                    return true;
                }
                self.category += 1;
                draw_cargo(cx.kernel, cx.world, self.category - 1, self.category);
                self.count_category(cx);
            }
            Phase::Sell => {}
            Phase::PresentUnit => {
                draw_cargo(cx.kernel, cx.world, self.category, self.category);
                show_capacity(cx.kernel, cx.world);
                self.credit(cx, 1);
                self.phase = if self.amount(cx) == 0 {
                    Phase::NextCategoryAt(now.wrapping_add(CATEGORY_HOLD))
                } else {
                    Phase::Sell
                };
                return true;
            }
            Phase::CloseAt(deadline) if reached(now, deadline) => {
                self.phase = Phase::Complete;
                return false;
            }
            _ => return true,
        }

        if self.amount(cx) == 0 {
            self.phase = Phase::NextCategoryAt(now.wrapping_add(CATEGORY_HOLD));
        } else {
            self.runtime.update(cx);
            if cx.world.activity() & CHECK_ABORT != 0
                || self.runtime.input().current().any_button_pressed()
            {
                self.skip(cx);
                self.phase = Phase::CloseAt(self.runtime.now().wrapping_add(HOLD));
            } else {
                self.remove(cx, 1);
                self.phase = Phase::PresentUnit;
            }
        }
        true
    }
}

pub(super) fn run(cx: &mut Cx<'_>, io: &mut Io<'_>) -> Option<u16> {
    let runtime = cx.kernel.input_runtime();
    draw_cargo(cx.kernel, cx.world, u8::MAX, u8::MAX);
    let mut sale = Sale {
        runtime: &*runtime,
        phase: Phase::HighlightAt(runtime.now().wrapping_add(HOLD)),
        category: 0,
        total: 0,
    };
    cx.run_input_frame(io, false, &mut sale);
    // A host observer can stop admission outright. Never leave an unpaid unit
    // behind, and do not publish the success dialogue for a stopped sale.
    if matches!(sale.phase, Phase::PresentUnit) {
        sale.credit(cx, 1);
    }
    let dimensions = cx.screen_dimensions();
    clear_sis_rect(cx.kernel, cx.world, dimensions, DRAW_SIS_DISPLAY);
    matches!(sale.phase, Phase::Complete).then_some(sale.total)
}
