//! Time domains at the input, host-dispatch and campaign boundaries.

/// An absolute reading of the wrapping host millisecond clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostMillis(pub u32);

impl HostMillis {
    /// Deadlines must be less than half a counter revolution away.
    pub fn remaining(self, now: Self) -> u32 {
        let remaining = self.0.wrapping_sub(now.0);
        if (remaining as i32) > 0 {
            remaining
        } else {
            0
        }
    }
}

/// A duration measured at 840 ticks per second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameTicks(pub u32);

impl GameTicks {
    pub fn milliseconds(self) -> u32 {
        u32::try_from(u64::from(self.0) * 1000 / 840).unwrap_or(u32::MAX)
    }
}

/// An absolute deadline in the wrapping 840-Hz game clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameTickDeadline(pub u32);

impl GameTickDeadline {
    pub fn remaining(self, now: Self) -> Option<GameTicks> {
        let remaining = self.0.wrapping_sub(now.0);
        ((remaining as i32) > 0).then_some(GameTicks(remaining))
    }
}

/// Calendar progression, independent of presentation and host clocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CampaignDays(pub u32);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadlines_cross_wrap_without_becoming_overdue() {
        assert_eq!(HostMillis(4).remaining(HostMillis(u32::MAX - 3)), 8);
        assert_eq!(HostMillis(4).remaining(HostMillis(4)), 0);
        assert_eq!(HostMillis(4).remaining(HostMillis(5)), 0);
        assert_eq!(
            GameTickDeadline(4).remaining(GameTickDeadline(u32::MAX - 3)),
            Some(GameTicks(8))
        );
        assert_eq!(GameTickDeadline(4).remaining(GameTickDeadline(4)), None);
        assert_eq!(GameTickDeadline(4).remaining(GameTickDeadline(5)), None);
    }
}
