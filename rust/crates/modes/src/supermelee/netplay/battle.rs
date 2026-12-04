//! One lockstep driver per admitted match, borrowing the retained peer session.
use super::{
    netconnection::{Effect, Event, Rejected},
    packet::Packet,
    session::SessionCore,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};
use uqm_engine::battle::net::{
    BattleNet, NetState, ProtocolDriver, ProtocolNotice, ProtocolNoticeKind,
};
use uqm_engine::world::activity::{activity_flags::CHECK_ABORT, ActivityControl};

impl SessionCore {
    pub(crate) fn effect(&self, event: Event, driver: &mut dyn ProtocolDriver) {
        let kind = match event.effect {
            Effect::Seed(seed) => {
                driver.reseed(seed);
                return;
            }
            Effect::Connected => ProtocolNoticeKind::Connected,
            Effect::Error => ProtocolNoticeKind::Error,
            Effect::Closed => ProtocolNoticeKind::Closed,
            Effect::Abort(reason) => ProtocolNoticeKind::Abort(reason),
            Effect::ShipSelected => ProtocolNoticeKind::ShipSelected,
            Effect::Reset { reason, remote } => {
                self.with_notices(driver, |emit| self.flush_packet_queues(emit));
                ProtocolNoticeKind::Reset { reason, remote }
            }
            other => panic!("setup event requires the borrowed melee menu: {other:?}"),
        };
        driver.notice(ProtocolNotice {
            player: event.player,
            battle_active: event.battle_active,
            kind,
        });
    }

    pub(super) fn with_notices<T>(
        &self,
        driver: &mut dyn ProtocolDriver,
        action: impl FnOnce(&mut dyn FnMut(Event)) -> T,
    ) -> T {
        action(&mut |event| self.effect(event, driver))
    }
}
/// A session can lend this driver to packet dispatch, but only the running
/// battle and its input contexts retain it across callbacks.
pub(super) struct MatchDriver {
    session: Rc<SessionCore>,
    delay: usize,
    frame: Cell<u32>,
    active: Cell<bool>,
    inputs: RefCell<[VecDeque<u8>; 2]>,
    checksums: RefCell<Vec<FrameChecksums>>,
    end_frames: Cell<[u32; 2]>,
    selection: RefCell<Selection>,
}

#[derive(Clone, Default)]
struct FrameChecksums {
    local: u32,
    peer: [u32; 2],
}

#[derive(Default)]
struct Selection {
    mask: u16,
    available: [[bool; 14]; 2],
    choices: [Option<u16>; 2],
}

impl MatchDriver {
    pub(super) fn new(session: Rc<SessionCore>, delay: usize) -> Self {
        Self {
            session,
            delay,
            frame: Cell::new(0),
            active: Cell::new(false),
            inputs: RefCell::new(std::array::from_fn(|_| VecDeque::from(vec![0; delay]))),
            checksums: RefCell::new(vec![FrameChecksums::default(); window_len(delay)]),
            end_frames: Cell::new([0; 2]),
            selection: RefCell::default(),
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.get()
    }

    pub(super) fn receive_input(&self, player: usize, input: u8) -> Result<(), Rejected> {
        let mut inputs = self.inputs.borrow_mut();
        let fifo = &mut inputs[player];
        if fifo.len() == window_len(self.delay) {
            return Err(Rejected);
        }
        fifo.push_back(input);
        Ok(())
    }

    pub(super) fn take_input(&self, player: usize) -> Option<u8> {
        self.inputs.borrow_mut()[player].pop_front()
    }

    pub(super) fn receive_checksum(&self, side: usize, frame: u32, checksum: u32) {
        let current = self.frame.get() as usize;
        let frame = frame as usize;
        if (current.saturating_sub(self.delay)..=current + self.delay + 1).contains(&frame) {
            self.checksums.borrow_mut()[frame % window_len(self.delay)].peer[side] = checksum;
        }
    }

    pub(super) fn record_end_frame(&self, side: usize, target: u32) {
        let mut targets = self.end_frames.get();
        targets[side] = targets[side].max(target);
        self.end_frames.set(targets);
    }

    pub(super) fn announce_end_frame(&self, side: usize) -> u32 {
        let target = self.frame.get().wrapping_add(1);
        self.record_end_frame(side, target);
        target
    }

    pub(super) fn reached_end_frame(&self, side: usize) -> bool {
        self.frame.get() >= self.end_frames.get()[side]
    }

    pub(super) fn select_remote(&self, side: usize, choice: u16) -> Result<(), Rejected> {
        let mut selection = self.selection.borrow_mut();
        if selection.mask & (1 << side) == 0 || selection.choices[side].is_some() {
            return Err(Rejected);
        }
        let available = &selection.available[side];
        let valid = if choice == u16::MAX {
            available.iter().any(|&slot| slot)
        } else {
            available.get(usize::from(choice)) == Some(&true)
        };
        if !valid {
            return Err(Rejected);
        }
        selection.choices[side] = Some(choice);
        Ok(())
    }
}

fn window_len(delay: usize) -> usize {
    2 * delay + 2
}

impl BattleNet for MatchDriver {
    fn poll(&self, driver: &mut dyn ProtocolDriver) {
        let renderer = driver.renderer().clone();
        self.session.with_notices(driver, |emit| {
            self.session.net_input_with(&renderer, 0, emit)
        });
    }
    fn flush(&self, driver: &mut dyn ProtocolDriver) {
        self.session
            .with_notices(driver, |emit| self.session.flush_packet_queues(emit));
    }
    fn all_connected(&self) -> bool {
        self.session.all_connected()
    }
    fn player_order(&self, index: u16) -> u16 {
        let discriminants = std::array::from_fn::<_, 2, _>(|side| {
            self.session
                .connection(side)
                .map(|conn| conn.flags.discriminant)
        });
        if discriminants[0] == Some(false) || discriminants[1] == Some(true) {
            index
        } else {
            1u16.wrapping_sub(index)
        }
    }
    fn local_input(
        &self,
        side: usize,
        input: u8,
        activity: &ActivityControl,
        driver: &mut dyn ProtocolDriver,
    ) -> u8 {
        // Replay still runs the AI (including its RNG draws); the remote input wins.
        if self.session.replay_remote_player == Some(side) {
            return self.remote_input(side, activity, driver);
        }
        self.session.queue_all(Packet::BattleInput(input));
        self.flush(driver);
        assert!(
            self.receive_input(side, input).is_ok(),
            "local input FIFO full"
        );
        self.take_input(side)
            .unwrap_or_else(|| panic!("local input FIFO empty after push"))
    }
    fn remote_input(
        &self,
        side: usize,
        activity: &ActivityControl,
        driver: &mut dyn ProtocolDriver,
    ) -> u8 {
        let connected = || {
            self.session
                .connection(side)
                .is_some_and(|conn| conn.flags.connected)
        };
        loop {
            if let Some(input) = self.take_input(side) {
                return input;
            }
            self.poll(driver);
            if let Some(input) = self.take_input(side) {
                return input;
            }
            if !connected() {
                activity.raise_flags(CHECK_ABORT);
                return 0;
            }
            if activity.activity() & CHECK_ABORT != 0 {
                return 0;
            }
            let renderer = driver.renderer().clone();
            self.session.with_notices(driver, |emit| {
                self.session.net_input_blocking(&renderer, 500, emit)
            });
            if !connected() {
                activity.raise_flags(CHECK_ABORT);
                return 0;
            }
        }
    }
    fn advance_frame(&self) {
        self.frame.set(self.frame.get().wrapping_add(1));
    }
    fn sample_checksum(&self, cx: &uqm_engine::battle::Cx<'_>) -> Option<u32> {
        self.session
            .has_peers()
            .then(|| super::checksum::game_checksum(cx))
    }
    fn send_checksum(&self, checksum: u32, driver: &mut dyn ProtocolDriver) {
        let frame = self.frame.get();
        self.session.queue_all(Packet::Checksum { frame, checksum });
        self.flush(driver);
        self.checksums.borrow_mut()[frame as usize % window_len(self.delay)].local = checksum;
    }
    fn verify_delayed_checksum(&self) -> bool {
        let Some(frame) = (self.frame.get() as usize).checked_sub(self.delay) else {
            return true;
        };
        let checksums = self.checksums.borrow();
        let slot = &checksums[frame % checksums.len()];
        (0..2).all(|side| self.session.connection(side).is_none() || slot.local == slot.peer[side])
    }
    fn reset(&self, reason: u32, driver: &mut dyn ProtocolDriver) {
        self.session
            .with_notices(driver, |emit| self.session.reset_connections(reason, emit));
    }
    fn negotiate(&self, notify: bool, state: NetState, driver: &mut dyn ProtocolDriver) -> bool {
        if state == NetState::InBattle {
            self.end_frames.set([0; 2]);
        }
        self.session
            .negotiate_ready_connections(notify, state, driver)
    }
    fn wait_reset(&self, state: NetState, driver: &mut dyn ProtocolDriver) {
        self.session.wait_reset_connections(state, driver);
    }
    fn end_ready(&self, side: usize, driver: &mut dyn ProtocolDriver) -> bool {
        self.session.ready_for_battle_end_player(self, side, driver)
    }
    fn ship_selected(&self, choice: u16) {
        if self.session.replay_remote_player.is_none() {
            self.session.queue_all(Packet::SelectShip(choice));
        }
    }
    fn begin(&self) {
        assert!(!self.active.replace(true), "match already started");
    }
    fn finish(&self) {
        assert!(self.active.replace(false), "no active match");
    }
    fn begin_selection(&self, mask: u16, available: [[bool; 14]; 2]) {
        let mut selection = self.selection.borrow_mut();
        assert_eq!(selection.mask, 0, "selection already active");
        *selection = Selection {
            mask,
            available,
            choices: [None; 2],
        };
    }
    fn selected(&self, side: usize) -> Option<u16> {
        self.selection.borrow().choices[side]
    }
    fn finish_selection(&self, picked: bool) {
        if !picked {
            self.session.cancel_ship_selection();
        }
        *self.selection.borrow_mut() = Selection::default();
    }
}
