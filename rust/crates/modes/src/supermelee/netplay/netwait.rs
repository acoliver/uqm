//! Ordered ready/reset exchanges across the caller's input frames.
use super::netconnection::{NetConnection, ReadyAction};
use std::rc::Rc;
use uqm_engine::battle::net::NetState;
use uqm_engine::battle::net::ProtocolDriver;
const NETWORK_POLL_DELAY: u32 = uqm_engine::time::counter_abi::ONE_SECOND / 24;

#[derive(Clone, Copy)]
enum Exchange {
    Ready(usize),
    Reset(usize),
}
impl Exchange {
    fn pending(self, conn: &NetConnection) -> bool {
        match self {
            Self::Ready(generation) => conn.ready_generation == generation,
            Self::Reset(generation) => conn.reset_generation == generation,
        }
    }
}

impl super::session::SessionCore {
    pub fn negotiate_ready_connections(
        &self,
        notify: bool,
        next: NetState,
        driver: &mut dyn ProtocolDriver,
    ) -> bool {
        self.wait_connections(|side| self.negotiate_ready(side, notify, next, driver))
    }
    pub fn wait_reset_connections(&self, next: NetState, driver: &mut dyn ProtocolDriver) -> bool {
        self.wait_connections(|side| {
            let (identity, exchange, effects) = {
                let mut conn = self
                    .connection_mut(side)
                    .unwrap_or_else(|| panic!("reset connection"));
                let exchange = Exchange::Reset(conn.reset_generation);
                conn.register_reset(next);
                if !exchange.pending(&conn) {
                    return true;
                }
                let effects = if conn.local_reset_pending() {
                    Vec::new()
                } else {
                    conn.local_reset(super::ResetReason::ManualReset as u32)
                };
                (conn.identity.clone(), exchange, effects)
            };
            self.with_notices(driver, |emit| self.apply_events(effects, emit));
            self.with_notices(driver, |emit| self.flush_packet_queues(emit));
            self.wait_exchange(side, &identity, exchange, driver)
        })
    }
    fn wait_connections(&self, mut wait: impl FnMut(usize) -> bool) -> bool {
        let mut completed = true;
        for side in 0..2 {
            let Some(connected) = self.connection(side).map(|conn| conn.flags.connected) else {
                continue;
            };
            if !connected || !wait(side) {
                completed = false;
            }
        }
        completed
    }
    fn wait_exchange(
        &self,
        side: usize,
        identity: &Rc<()>,
        exchange: Exchange,
        driver: &mut dyn ProtocolDriver,
    ) -> bool {
        let pending = || {
            self.connection(side)
                .filter(|conn| conn.is_peer(identity) && conn.flags.connected)
                .map(|conn| exchange.pending(&conn))
        };
        if pending() == Some(true) {
            let mut poll = |driver: &mut dyn ProtocolDriver| {
                let renderer = driver.renderer().clone();
                self.with_notices(driver, |emit| {
                    self.net_input_blocking(&renderer, NETWORK_POLL_DELAY, emit)
                });
                pending() == Some(true)
            };
            if !self.replay_wait(|| poll(driver)) {
                driver.wait(&mut poll);
            }
        }
        pending() == Some(false)
    }
    fn negotiate_ready(
        &self,
        side: usize,
        notify: bool,
        next: NetState,
        driver: &mut dyn ProtocolDriver,
    ) -> bool {
        let (identity, exchange, effects) = {
            let mut conn = self
                .connection_mut(side)
                .unwrap_or_else(|| panic!("ready connection"));
            let exchange = Exchange::Ready(conn.ready_generation);
            let effects = conn.local_ready(
                ReadyAction::Transition(next),
                notify,
                self.frame_count.get(),
            );
            (conn.identity.clone(), exchange, effects)
        };
        self.with_notices(driver, |emit| self.apply_events(effects, emit));
        self.with_notices(driver, |emit| self.flush_packet_queues(emit));
        self.wait_exchange(side, &identity, exchange, driver)
    }
    pub(super) fn ready_for_battle_end_player(
        &self,
        side: usize,
        driver: &mut dyn ProtocolDriver,
    ) -> bool {
        let state = self
            .connection(side)
            .unwrap_or_else(|| panic!("end connection"))
            .state;
        if state == NetState::InterBattle || state == NetState::InSetup {
            return true;
        }
        if state == NetState::InBattle {
            let effects = {
                let mut conn = self
                    .connection_mut(side)
                    .unwrap_or_else(|| panic!("end connection"));
                if conn.ready_action().is_some() {
                    return false;
                }
                conn.local_ready(ReadyAction::EndBattle, true, self.frame_count.get())
            };
            self.with_notices(driver, |emit| self.apply_events(effects, emit));
            if self
                .connection(side)
                .unwrap_or_else(|| panic!("end connection"))
                .state
                == NetState::InBattle
            {
                return false;
            }
        }
        let conn = self
            .connection(side)
            .unwrap_or_else(|| panic!("end connection"));
        assert!(conn.state == NetState::EndingBattle || conn.state == NetState::EndingBattle2);
        if self.frame_count.get() < conn.end_frame_count {
            return false;
        }
        let identity = conn.identity.clone();
        let exchange = Exchange::Ready(conn.ready_generation);
        let state = conn.state;
        drop(conn);
        if state == NetState::EndingBattle {
            if !self.wait_exchange(side, &identity, exchange, driver) {
                return false;
            }
            let conn = self
                .connection(side)
                .unwrap_or_else(|| panic!("end connection"));
            assert_eq!(conn.state, NetState::EndingBattle2);
            if self.frame_count.get() < conn.end_frame_count {
                return false;
            }
        }
        self.negotiate_ready(side, true, NetState::InterBattle, driver);
        true
    }
}
