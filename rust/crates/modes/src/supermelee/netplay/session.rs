use super::{
    battle::MatchDriver,
    netconnection::{NetConnection, Options},
};
use std::{
    cell::{Ref, RefCell, RefMut},
    rc::{Rc, Weak},
};

pub struct SessionCore {
    pub options: Options,
    pub(super) replay_remote_player: Option<usize>,
    pub(super) transport: RefCell<Box<dyn uqm_engine::host::Net>>,
    pub(super) connections: [RefCell<Option<NetConnection>>; 2],
    running: RefCell<Weak<MatchDriver>>,
}
impl SessionCore {
    fn new(transport: Box<dyn uqm_engine::host::Net>) -> Self {
        Self {
            options: Options::default(),
            replay_remote_player: None,
            transport: RefCell::new(transport),
            connections: std::array::from_fn(|_| RefCell::new(None)),
            running: RefCell::default(),
        }
    }
    pub fn connection(&self, player: usize) -> Option<Ref<'_, NetConnection>> {
        Ref::filter_map(self.connections[player].borrow(), Option::as_ref).ok()
    }
    pub(super) fn connection_mut(&self, player: usize) -> Option<RefMut<'_, NetConnection>> {
        RefMut::filter_map(self.connections[player].borrow_mut(), Option::as_mut).ok()
    }
    pub fn local_port(&self, socket: uqm_engine::host::Connection) -> std::io::Result<u16> {
        self.transport.borrow().local_port(socket)
    }
    pub(super) fn running(&self) -> Option<Rc<MatchDriver>> {
        self.running.borrow().upgrade()
    }
    pub(super) fn event(&self, player: usize, effect: super::Effect) -> super::Event {
        super::Event {
            player,
            battle_active: self.running().is_some_and(|run| run.is_active()),
            effect,
        }
    }
    pub(crate) fn replay_wait(&self, poll: impl FnMut() -> bool) -> bool {
        poll_replay_wait(self.replay_remote_player.is_some(), poll, || {
            uqm_engine::threading::pacing::yield_input_loop(uqm_engine::host::yield_now);
        })
    }
}
impl Default for SessionCore {
    fn default() -> Self {
        Self::new(uqm_engine::host::native_net())
    }
}
impl Drop for SessionCore {
    fn drop(&mut self) {
        for connection in &mut self.connections {
            if let Some(socket) = connection
                .get_mut()
                .as_mut()
                .and_then(|conn| conn.socket.take())
            {
                self.transport.get_mut().close(socket);
            }
        }
    }
}
#[derive(Debug, Default, Clone)]
pub struct NetplaySession(Rc<SessionCore>);
impl std::ops::Deref for NetplaySession {
    type Target = SessionCore;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl NetplaySession {
    pub fn battle_net(&self) -> std::rc::Rc<dyn uqm_engine::battle::net::BattleNet> {
        assert!(self.running().is_none(), "match already admitted");
        let running = Rc::new(MatchDriver::new(self.0.clone(), self.negotiated_delay()));
        *self.running.borrow_mut() = Rc::downgrade(&running);
        running
    }
    pub fn options_mut(&mut self) -> &mut Options {
        &mut std::rc::Rc::get_mut(&mut self.0)
            .unwrap_or_else(|| panic!("cannot edit options while battle owns the session"))
            .options
    }
    pub fn with_net(net: impl uqm_engine::host::Net + 'static) -> Self {
        Self(std::rc::Rc::new(SessionCore::new(Box::new(net))))
    }
    pub(crate) fn configure_peer(&mut self, side: usize, server: bool, port: u16) {
        let core = std::rc::Rc::get_mut(&mut self.0)
            .unwrap_or_else(|| panic!("menu exclusively owns the session"));
        core.options.peer[side] = super::netconnection::PeerOptions {
            server,
            host: "127.0.0.1".into(),
            port: port.to_string(),
        };
        core.replay_remote_player = Some(side);
        core.options.input_delay = 0;
    }
}
impl std::fmt::Debug for SessionCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionCore")
            .field("options", &self.options)
            .field("connections", &self.connections)
            .finish_non_exhaustive()
    }
}
fn poll_replay_wait(
    replay: bool,
    mut poll: impl FnMut() -> bool,
    mut yield_wait: impl FnMut(),
) -> bool {
    if !replay {
        return false;
    }
    while poll() {
        yield_wait();
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_menu_owns_teams_and_retains_the_protocol_across_battles() {
        let mut world = uqm_engine::World::default();
        let mut menu =
            crate::supermelee::session::MeleeSession::new(world.activity_control(), Vec::new());
        world.set_activity(0x1004);
        assert_eq!(menu.activity.activity(), 0x1004);
        assert_eq!(menu.phase, crate::supermelee::session::MenuPhase::Menu);
        assert_eq!(menu.melee_setup.teams.len(), 2);
        assert_eq!(menu.load.builtins.len(), 15);
        assert!(menu.h_music.is_none());
        drop(menu.netplay.battle_net());
        menu.melee_setup.teams[0].rename(b"owned fleet");
        drop(menu.netplay.battle_net());
        assert_eq!(menu.melee_setup.teams[0].c_name(), c"owned fleet");
    }
    #[test]
    fn the_session_reports_the_port_its_transport_bound() {
        use uqm_engine::host::{Connection, Net};
        struct Bound;
        impl Net for Bound {
            fn connect(&mut self, _: &str, _: &str) -> std::io::Result<Connection> {
                unreachable!("the session only asks for the port")
            }
            fn listen(&mut self, _: &str) -> std::io::Result<Connection> {
                Ok(Connection(7))
            }
            fn local_port(&self, connection: Connection) -> std::io::Result<u16> {
                assert_eq!(connection, Connection(7));
                Ok(45678)
            }
            fn poll(&mut self, _: Connection) -> std::io::Result<bool> {
                Ok(false)
            }
            fn send(&mut self, _: Connection, _: &[u8]) -> std::io::Result<usize> {
                Ok(0)
            }
            fn recv(&mut self, _: Connection, _: &mut [u8]) -> std::io::Result<usize> {
                Ok(0)
            }
            fn close(&mut self, _: Connection) {}
        }
        let mut net = Bound;
        let endpoint = net.listen("0").unwrap();
        let session = NetplaySession::with_net(net);
        assert_eq!(session.local_port(endpoint).unwrap(), 45678);
    }
    #[test]
    fn replay_protocol_waits_poll_without_admitting_input() {
        let mut polls = 0;
        let mut yields = 0;
        assert!(poll_replay_wait(
            true,
            || {
                polls += 1;
                polls <= 10_001
            },
            || yields += 1
        ));
        assert_eq!(polls, 10_002);
        assert_eq!(yields, 10_001);
        assert!(!poll_replay_wait(
            false,
            || panic!("native wait polled"),
            || panic!("native wait yielded")
        ));
    }
    #[test]
    fn configured_endpoint_text_remains_owned_by_the_session() {
        let mut session =
            NetplaySession::with_net(uqm_engine::network::loopback::LoopbackNet::default());
        session.configure_peer(1, false, 45678);
        assert!(!session.options.peer[1].server);
        assert_eq!(session.options.input_delay, 0);
        assert_eq!(session.options.peer[1].port, "45678");
    }
}
