use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

// Low word: mode/flags. Next word: unacknowledged signals. High word: signal epoch.
#[derive(Clone, Debug)]
pub struct ActivitySnapshot {
    value: u64,
    owner: Arc<AtomicU64>,
}
impl ActivitySnapshot {
    pub fn activity(&self) -> u16 {
        self.value as u16
    }
}

pub struct ActivityState {
    value: Arc<AtomicU64>,
}
impl ActivityState {
    pub fn new(value: u16) -> Self {
        Self {
            value: Arc::new(AtomicU64::new(u64::from(value))),
        }
    }
    pub fn snapshot(&self) -> ActivitySnapshot {
        ActivitySnapshot {
            value: self.value.load(Ordering::Relaxed),
            owner: self.value.clone(),
        }
    }
    pub fn activity(&self) -> u16 {
        self.value.load(Ordering::Relaxed) as u16
    }
    pub fn set_activity(&mut self, value: u16) {
        self.value
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                let pending = (current >> 16) as u16;
                Some((current & !0xffff) | u64::from(value | pending))
            })
            .unwrap_or_else(|_| unreachable!());
    }
    /// Consume only a request observed at this epoch. A later raise, including
    /// the same flag, remains pending and cannot be erased by a mode replacement.
    pub fn acknowledge(&mut self, seen: ActivitySnapshot, flags: u16) {
        assert!(
            Arc::ptr_eq(&self.value, &seen.owner),
            "foreign campaign signal acknowledgement"
        );
        self.value
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                let pending = if current >> 32 == seen.value >> 32 {
                    ((current >> 16) as u16) & !flags
                } else {
                    (current >> 16) as u16
                };
                Some((current & !(0xffff << 16)) | (u64::from(pending) << 16))
            })
            .unwrap_or_else(|_| unreachable!());
    }
    pub fn control(&self) -> ActivityControl {
        ActivityControl {
            value: self.value.clone(),
        }
    }
}

/// Cross-thread flag signaling without sharing the campaign world.
#[derive(Clone)]
pub struct ActivityControl {
    value: Arc<AtomicU64>,
}
impl ActivityControl {
    pub fn activity(&self) -> u16 {
        self.value.load(Ordering::Relaxed) as u16
    }
    pub fn raise_flags(&self, flags: u16) -> u16 {
        assert_eq!(flags & 0xff, 0, "signals cannot replace the campaign mode");
        self.value
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                let epoch = (current >> 32)
                    .checked_add(1)
                    .filter(|&next| next <= u64::from(u32::MAX))
                    .unwrap_or_else(|| panic!("campaign signal epoch exhausted"));
                Some(
                    (epoch << 32)
                        | (current & 0xffff_ffff)
                        | u64::from(flags)
                        | (u64::from(flags) << 16),
                )
            })
            .unwrap_or_else(|_| unreachable!()) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[should_panic(expected = "foreign campaign signal acknowledgement")]
    fn acknowledgement_cannot_consume_another_campaigns_request() {
        let first = ActivityState::new(4);
        let mut second = ActivityState::new(4);
        second.acknowledge(first.snapshot(), 0x4000);
    }
    #[test]
    fn intervening_stop_survives_mode_commit_and_stale_acknowledgement() {
        let mut state = ActivityState::new(4);
        let other = ActivityState::new(3);
        let seen = state.snapshot();
        let signal = state.control();
        std::thread::scope(|scope| {
            scope.spawn(move || assert_eq!(signal.raise_flags(0x4000), 4));
        });
        state.acknowledge(seen, 0x4000);
        state.set_activity(3);
        assert_eq!(state.activity(), 0x4003);
        assert_eq!(other.activity(), 3);
        let seen = state.snapshot();
        state.acknowledge(seen, 0x4000);
        state.set_activity(4);
        assert_eq!(state.activity(), 4);
    }
    #[test]
    fn repeated_stop_after_snapshot_is_not_consumed_with_its_predecessor() {
        let mut state = ActivityState::new(4);
        let signal = state.control();
        assert_eq!(signal.raise_flags(0x4000), 4);
        let seen = state.snapshot();
        assert_eq!(signal.raise_flags(0x4000), 0x4004);
        state.acknowledge(seen, 0x4000);
        state.set_activity(0);
        assert_eq!(state.activity(), 0x4000);
    }
}
