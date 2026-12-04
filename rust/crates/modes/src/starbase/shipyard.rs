//! Ship prices and crew purchase rules used by the live hangar.

/// `RACE_SHIP_COST` (`races.h`), indexed by the `avail_race_q` position.
pub const SHIP_COST: [u16; 23] = [
    1600, 3000, 1100, 2300, 2000, 500, 1800, 1600, 1000, 2200, 1200, 2300, 3600, 1700, 1000, 2100,
    4400, 700, 3000, 600, 1300, 3000, 2300,
];

/// `CREW_EXPENSE_THRESHOLD` (`sis.h`): past this many crew bought, each
/// crew member costs two RU more.
pub const CREW_EXPENSE_THRESHOLD: i32 = 1000;
/// The crew counters after `CrewTransaction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrewTotals {
    /// `MAKE_WORD (CREW_PURCHASED0, CREW_PURCHASED1)`, a C `SIZE`.
    pub purchased: i16,
    /// `GLOBAL (CrewCost)`.
    pub crew_cost: u8,
    /// The price crossed the threshold: the menu price must be redrawn.
    pub cost_changed: bool,
}

/// `CrewTransaction` (`shipyard.c:316-358`) for a nonzero `delta`.
#[must_use]
pub fn crew_transaction(purchased: i16, crew_cost: u8, delta: i16) -> CrewTotals {
    let mut totals = CrewTotals {
        purchased,
        crew_cost,
        cost_changed: false,
    };
    let delta = i32::from(delta);
    // `SIZE crew_bought = (SIZE)... + crew_delta`
    let mut bought = i32::from((i32::from(purchased) + delta) as i16);
    if bought < 0 {
        bought = if delta < 0 { 0 } else { 0x7FFF };
    } else if delta > 0 {
        if bought >= CREW_EXPENSE_THRESHOLD && bought - delta < CREW_EXPENSE_THRESHOLD {
            totals.crew_cost = crew_cost.wrapping_add(2);
            totals.cost_changed = true;
        }
    } else if bought < CREW_EXPENSE_THRESHOLD && bought - delta >= CREW_EXPENSE_THRESHOLD {
        totals.crew_cost = crew_cost.wrapping_sub(2);
        totals.cost_changed = true;
    }
    totals.purchased = bought as i16;
    totals
}

/// The RU a dismissed crew member returns (`shipyard.c:468`, `:581`).
#[must_use]
pub fn dismiss_refund(crew_cost: u8, purchased: i16) -> i32 {
    let step = if i32::from(purchased) == CREW_EXPENSE_THRESHOLD {
        2
    } else {
        0
    };
    i32::from(crew_cost) - step
}
