use super::{days_in_month, CEvent, ScheduledEvent, NUM_EVENTS};
use crate::battle::link_queue::{LinkQueue, LinkView};
use crate::collections::pool::OrderedPool;

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub struct DayPhase {
    pub day_index: u8,
    pub month_index: u8,
    pub year_index: u16,
    pub tick_count: i16,
    pub day_in_ticks: i16,
}

pub struct CampaignCalendar {
    pub phase: DayPhase,
    initialized: bool,
    events: OrderedPool<CEvent, NUM_EVENTS>,
}
impl CampaignCalendar {
    pub fn new() -> Self {
        Self {
            phase: DayPhase::default(),
            initialized: false,
            events: OrderedPool::new(),
        }
    }
    pub fn date(&self) -> (u8, u8, u16) {
        (
            self.phase.month_index,
            self.phase.day_index,
            self.phase.year_index,
        )
    }

    pub fn set_rate(&mut self, seconds_per_day: i32) {
        crate::logging::diagnostic("RUST_CLOCK_RATE");
        let new_day_in_ticks = seconds_per_day * 24;
        let clock = &mut self.phase;
        let new_tick_count = if clock.day_in_ticks == 0 {
            new_day_in_ticks as i16
        } else if clock.tick_count == 0 {
            0
        } else {
            let result =
                i32::from(clock.tick_count) * new_day_in_ticks / i32::from(clock.day_in_ticks);
            if result == 0 {
                1
            } else {
                result as i16
            }
        };
        clock.day_in_ticks = new_day_in_ticks as i16;
        clock.tick_count = new_tick_count;
    }

    pub fn is_running(&self) -> bool {
        crate::logging::diagnostic("RUST_CLOCK_RUNNING");
        self.phase.day_in_ticks != 0
    }

    pub fn tick(&mut self) -> bool {
        if self.phase.tick_count > 0 {
            self.phase.tick_count -= 1;
        }
        if self.phase.tick_count <= 0 && self.phase.day_in_ticks > 0 {
            self.phase.tick_count = self.phase.day_in_ticks;
            self.advance_date();
            true
        } else {
            false
        }
    }

    pub fn advance_date(&mut self) {
        let clock = &mut self.phase;
        clock.day_index += 1;
        if clock.day_index > days_in_month(clock.month_index, clock.year_index) {
            clock.day_index = 1;
            clock.month_index += 1;
            if clock.month_index > 12 {
                clock.month_index = 1;
                clock.year_index += 1;
            }
        }
    }

    pub fn restart_day(&mut self) {
        self.phase.tick_count = self.phase.day_in_ticks;
    }

    pub fn initialized(&self) -> bool {
        self.initialized
    }
    pub fn init(&mut self) {
        self.clear();
        self.phase = DayPhase {
            day_index: 17,
            month_index: 2,
            year_index: crate::time::clock_abi::START_YEAR,
            tick_count: 0,
            day_in_ticks: 0,
        };
        crate::logging::diagnostic("RUST_CLOCK_INIT");
        self.initialized = true;
    }
    pub fn uninit(&mut self) {
        self.clear();
        self.phase.tick_count = 0;
        self.phase.day_in_ticks = 0;
        crate::logging::diagnostic("RUST_CLOCK_UNINIT");
        self.initialized = false;
    }
    pub fn events(&mut self) -> LinkQueue<'_, ScheduledEvent, NUM_EVENTS> {
        LinkQueue::from_pool(&mut self.events)
    }
    pub fn events_ref(&self) -> LinkView<'_, ScheduledEvent, NUM_EVENTS> {
        LinkView::borrow_pool(&self.events)
    }
    pub fn clear(&mut self) {
        self.events.reinit();
    }
}
impl Default for CampaignCalendar {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ScheduleOutcome {
    Immediate,
    Queued(crate::battle::link_queue::LinkId<ScheduledEvent>),
    Past,
    Full,
}

impl ScheduleOutcome {
    pub fn queued_id(self) -> Option<crate::battle::link_queue::LinkId<ScheduledEvent>> {
        match self {
            Self::Queued(id) => Some(id),
            _ => None,
        }
    }
}
