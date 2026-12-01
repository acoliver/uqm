//! Owned battle input and dispatch. Each installed context belongs to its player.

use crate::battle::net::{BattleNet, ProtocolDriver};
use std::rc::Rc;

pub const NUM_PLAYERS: usize = 2;
const NETWORK_CONTROL: u8 = 8;

impl super::super::Kernel {
    /// Install a local input for `player`'s control method.
    pub fn install_player_input(&mut self, player: u16) {
        let input = InputContext::new(player, self.player_control[usize::from(player)]);
        self.install(input);
    }

    /// Install every player's input; a network-controlled player reads `network`.
    pub fn install_player_inputs(&mut self, network: Option<&Rc<dyn BattleNet>>) {
        for player in 0..NUM_PLAYERS as u16 {
            let control = self.player_control[usize::from(player)];
            let input = if control & 15 == NETWORK_CONTROL {
                let net = network.unwrap_or_else(|| panic!("network input requires its session"));
                InputContext::remote(player, net.clone())
            } else {
                InputContext::new(player, control)
            };
            self.install(input);
        }
    }

    fn install(&mut self, input: InputContext) {
        let slot = &mut self.player_input[usize::from(input.player)];
        assert!(slot.is_none(), "player input already installed");
        *slot = Some(input);
    }

    pub fn clear_player_input(&mut self, player: u16) {
        self.player_input[usize::from(player)] = None;
    }

    pub fn clear_player_inputs(&mut self) {
        for player in 0..NUM_PLAYERS as u16 {
            self.clear_player_input(player);
        }
    }

    pub fn replace_player_input(
        &mut self,
        side: usize,
        input: Option<InputContext>,
    ) -> Option<InputContext> {
        if let Some(input) = &input {
            assert_eq!(
                usize::from(input.player()),
                side,
                "input belongs to another player"
            );
        }
        std::mem::replace(&mut self.player_input[side], input)
    }

    pub fn player_order(&self, rank: u16) -> u16 {
        for side in 0..NUM_PLAYERS {
            if self.player_control[side] & NETWORK_CONTROL != 0 {
                return self.player_input[side]
                    .as_ref()
                    .unwrap_or_else(|| panic!("missing player input"))
                    .network()
                    .player_order(rank);
            }
        }
        1u16.wrapping_sub(rank)
    }
}

#[derive(Clone)]
pub enum InputSource {
    Human,
    Computer,
    Network(Rc<dyn BattleNet>),
}

#[derive(Clone)]
pub struct InputContext {
    player: u16,
    source: InputSource,
}

impl InputContext {
    /// A human or computer input.
    pub fn new(player: u16, control: u8) -> Self {
        let source = match control & 15 {
            1 => InputSource::Human,
            2 | 6 => InputSource::Computer,
            NETWORK_CONTROL => panic!("network input requires its session"),
            _ => panic!("invalid battle control method {control}"),
        };
        Self::with_source(player, source)
    }

    /// An input read from a connected peer.
    pub fn remote(player: u16, net: Rc<dyn BattleNet>) -> Self {
        Self::with_source(player, InputSource::Network(net))
    }

    fn with_source(player: u16, source: InputSource) -> Self {
        assert!(usize::from(player) < NUM_PLAYERS, "invalid battle player");
        Self { player, source }
    }

    pub fn player(&self) -> u16 {
        self.player
    }

    pub fn source(&self) -> &InputSource {
        &self.source
    }

    pub fn network(&self) -> &dyn BattleNet {
        match &self.source {
            InputSource::Network(net) => &**net,
            _ => panic!("local input has no network session"),
        }
    }

    pub fn battle_end_ready(&self, driver: &mut dyn ProtocolDriver) -> bool {
        match &self.source {
            InputSource::Human | InputSource::Computer => true,
            InputSource::Network(net) => net.end_ready(usize::from(self.player), driver),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::net::NetState;

    #[test]
    fn installed_inputs_use_each_players_control_and_clear_independently() {
        let mut game = crate::Game::new();
        game.kernel.player_control = [1 | 16, 2 | 64];
        game.kernel.install_player_inputs(None);
        assert!(matches!(
            game.kernel.player_input[0].as_ref().unwrap().source(),
            InputSource::Human
        ));
        assert!(matches!(
            game.kernel.player_input[1].as_ref().unwrap().source(),
            InputSource::Computer
        ));
        game.kernel.clear_player_input(0);
        assert!(game.kernel.player_input[0].is_none());
        assert_eq!(game.kernel.player_input[1].as_ref().unwrap().player(), 1);
        game.kernel.clear_player_inputs();
        assert!(game.kernel.player_input.iter().all(Option::is_none));
        game.kernel.player_control[0] = NETWORK_CONTROL;
        let net: Rc<dyn BattleNet> = test_net();
        game.kernel.install_player_inputs(Some(&net));
        assert!(matches!(
            game.kernel.player_input[0].as_ref().unwrap().source(),
            InputSource::Network(installed) if Rc::ptr_eq(installed, &net)
        ));
        assert!(matches!(
            game.kernel.player_input[1].as_ref().unwrap().source(),
            InputSource::Computer
        ));
    }

    #[test]
    #[should_panic(expected = "network input requires its session")]
    fn a_network_player_cannot_be_installed_without_its_session() {
        let mut kernel = crate::Kernel::new();
        kernel.player_control = [1, NETWORK_CONTROL];
        kernel.install_player_inputs(None);
    }

    #[test]
    #[should_panic(expected = "player input already installed")]
    fn installing_an_input_requires_an_empty_player_slot() {
        let mut game = crate::Game::new();
        game.kernel.player_control[0] = 1;
        game.kernel.install_player_input(0);
        game.kernel.install_player_input(0);
    }

    struct NoProtocol(crate::graphics::renderer::Renderer);
    impl ProtocolDriver for NoProtocol {
        fn renderer(&self) -> &crate::graphics::renderer::Renderer {
            &self.0
        }
        fn notice(&mut self, notice: super::super::net::ProtocolNotice) {
            panic!("unexpected protocol notice: {notice:?}");
        }
        fn wait(&mut self, _: &mut super::super::net::ProtocolPoll<'_>) {
            panic!("unexpected wait");
        }
        fn reseed(&mut self, seed: u32) {
            panic!("unexpected peer seed {seed}");
        }
    }

    struct TestNet {
        ready: std::cell::Cell<bool>,
        player: std::cell::Cell<Option<usize>>,
    }

    fn test_net() -> Rc<TestNet> {
        Rc::new(TestNet {
            ready: std::cell::Cell::new(false),
            player: std::cell::Cell::new(None),
        })
    }
    impl BattleNet for TestNet {
        fn end_ready(&self, side: usize, _: &mut dyn ProtocolDriver) -> bool {
            self.player.set(Some(side));
            self.ready.get()
        }
        fn poll(&self, _: &mut dyn ProtocolDriver) {
            unreachable!()
        }
        fn flush(&self, _: &mut dyn ProtocolDriver) {
            unreachable!()
        }
        fn all_connected(&self) -> bool {
            unreachable!()
        }
        fn peer_count(&self) -> usize {
            unreachable!()
        }
        fn player_order(&self, rank: u16) -> u16 {
            rank
        }
        fn input_delay(&self) -> usize {
            unreachable!()
        }
        fn local_input(
            &self,
            _: usize,
            _: u8,
            _: &crate::world::activity::ActivityControl,
            _: &mut dyn ProtocolDriver,
        ) -> u8 {
            unreachable!()
        }
        fn remote_input(
            &self,
            _: usize,
            _: &crate::world::activity::ActivityControl,
            _: &mut dyn ProtocolDriver,
        ) -> u8 {
            unreachable!()
        }
        fn set_frame(&self, _: u32) {
            unreachable!()
        }
        fn frame(&self) -> u32 {
            unreachable!()
        }
        fn record_checksum(&self, _: u32, _: u32, _: &mut dyn ProtocolDriver) {
            unreachable!()
        }
        fn verify_checksum(&self, _: u32) -> bool {
            unreachable!()
        }
        fn reset(&self, _: u32, _: &mut dyn ProtocolDriver) {
            unreachable!()
        }
        fn negotiate(&self, _: bool, _: NetState, _: &mut dyn ProtocolDriver) -> bool {
            unreachable!()
        }
        fn set_state(&self, _: NetState) {
            unreachable!()
        }
        fn wait_reset(&self, _: NetState, _: &mut dyn ProtocolDriver) {
            unreachable!()
        }
        fn init_end_frames(&self) {
            unreachable!()
        }
        fn ship_selected(&self, _: u16) {
            unreachable!()
        }
        fn begin(&self) {
            unreachable!()
        }
        fn finish(&self) {
            unreachable!()
        }
        fn begin_selection(&self, _: u16, _: [[bool; 14]; 2]) {
            unreachable!()
        }
        fn selected(&self, _: usize) -> Option<u16> {
            unreachable!()
        }
        fn end_selection(&self) {
            unreachable!()
        }
    }

    #[test]
    fn input_replacement_returns_the_owned_previous_context_and_preserves_other_player() {
        let mut kernel = crate::Kernel::new();
        assert!(kernel
            .replace_player_input(1, Some(InputContext::new(1, 2)))
            .is_none());
        assert!(kernel
            .replace_player_input(0, Some(InputContext::new(0, 1)))
            .is_none());
        let saved = kernel
            .replace_player_input(0, Some(InputContext::new(0, 2)))
            .unwrap();
        assert!(matches!(saved.source(), InputSource::Human));
        let computer = kernel.replace_player_input(0, Some(saved)).unwrap();
        assert!(matches!(computer.source(), InputSource::Computer));
        assert!(matches!(
            kernel.player_input[0].as_ref().unwrap().source(),
            InputSource::Human
        ));
        assert!(matches!(
            kernel.player_input[1].as_ref().unwrap().source(),
            InputSource::Computer
        ));
        assert!(kernel.replace_player_input(0, None).is_some());
        assert!(kernel.replace_player_input(0, None).is_none());
    }

    #[test]
    #[should_panic(expected = "input belongs to another player")]
    fn input_cannot_be_installed_on_another_players_slot() {
        crate::Kernel::new().replace_player_input(0, Some(InputContext::new(1, 1)));
    }

    #[test]
    fn network_readiness_follows_the_connected_session_and_its_player() {
        let net = test_net();
        let context = InputContext::remote(1, net.clone());
        assert!(
            !context.battle_end_ready(&mut NoProtocol(crate::graphics::renderer::Renderer::new()))
        );
        assert_eq!(net.player.get(), Some(1));
        net.ready.set(true);
        assert!(
            context.battle_end_ready(&mut NoProtocol(crate::graphics::renderer::Renderer::new()))
        );
        let copy = context.clone();
        net.ready.set(false);
        assert!(!copy.battle_end_ready(&mut NoProtocol(crate::graphics::renderer::Renderer::new())));
    }

    #[test]
    fn player_order_uses_the_borrowed_kernel_and_connected_network() {
        let mut kernel = crate::Kernel::new();
        kernel.player_control = [1, 6];
        assert_eq!([kernel.player_order(0), kernel.player_order(1)], [1, 0]);
        for side in 0..2 {
            kernel.player_control = [1, 6];
            kernel.player_control[side] = 8;
            let context = InputContext::remote(side as u16, test_net());
            kernel.player_input = [None, None];
            kernel.player_input[side] = Some(context);
            assert_eq!([kernel.player_order(0), kernel.player_order(1)], [0, 1]);
        }
    }

    #[test]
    fn local_control_kinds_keep_player_identity_and_are_ready() {
        for player in 0..NUM_PLAYERS as u16 {
            for control in [1, 2, 6, 1 | 16, 2 | 64] {
                let context = InputContext::new(player, control);
                assert_eq!(context.player(), player);
                assert!(context
                    .battle_end_ready(&mut NoProtocol(crate::graphics::renderer::Renderer::new())));
                assert_eq!(
                    matches!(context.source(), InputSource::Human),
                    control & 15 == 1
                );
            }
        }
    }

    #[test]
    #[should_panic(expected = "invalid battle player")]
    fn invalid_player_is_rejected() {
        InputContext::new(2, 1);
    }

    #[test]
    #[should_panic(expected = "invalid battle control method")]
    fn invalid_control_is_rejected() {
        InputContext::new(0, 0);
    }

    #[test]
    #[should_panic(expected = "network input requires its session")]
    fn network_control_cannot_build_a_local_input() {
        InputContext::new(1, 8);
    }

    #[test]
    #[should_panic(expected = "local input has no network session")]
    fn local_input_has_no_network_session() {
        InputContext::new(0, 1).network();
    }

    #[test]
    #[should_panic(expected = "missing player input")]
    fn network_player_order_requires_an_installed_context() {
        let mut kernel = crate::Kernel::new();
        kernel.player_control = [8, 1];
        kernel.player_input = [None, None];
        kernel.player_order(0);
    }
}
