use super::*;
use std::{cell::RefCell, rc::Rc};
use uqm_engine::{
    battle::{input::InputContext, net::ProtocolNoticeKind, Battle},
    input::{Frame, InputRuntime, InputSession},
    observe::{Observer, Unobserved},
    Game,
};

struct Runtime {
    input: InputSession,
    resets: Rc<RefCell<Vec<bool>>>,
}

impl InputRuntime for Runtime {
    fn input(&self) -> &InputSession {
        &self.input
    }

    fn observer(&self) -> Box<dyn Observer> {
        Box::new(Unobserved)
    }

    fn yield_poll(&self, _: &mut uqm_engine::battle::Cx<'_>) {
        panic!("unexpected unthrottled pacing");
    }
    fn sleep(&self, _: &mut uqm_engine::battle::Cx<'_>, _: u32) {
        panic!("unexpected pacing");
    }
    fn sleep_until(&self, _: &mut uqm_engine::battle::Cx<'_>, _: u32) {
        panic!("unexpected pacing");
    }
    fn flush(&self) {
        self.input().clear_menu_state();
    }
    fn confirm_exit(&self, _: &mut uqm_engine::battle::Cx<'_>) -> bool {
        panic!("unexpected confirmation");
    }

    fn update(&self, _: &mut Cx<'_>) {}

    fn run(&self, cx: &mut Cx<'_>, io: &mut Io<'_>, reset: bool, frame: &mut dyn Frame) {
        self.resets.borrow_mut().push(reset);
        while frame.frame(cx, io) {}
    }

    fn battle_input(&self, _: &InputContext) -> u8 {
        0
    }
}

#[test]
fn notices_and_wait_polls_borrow_the_same_live_world_synchronously() {
    let mut game = Game::new();
    let resets = Rc::new(RefCell::new(Vec::new()));
    game.kernel.install_input_runtime(Rc::new(Runtime {
        input: InputSession::default(),
        resets: resets.clone(),
    }));
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut observer = Unobserved;
    let mut io = Io {
        observer: &mut observer,
    };
    let notice = ProtocolNotice {
        player: 1,
        battle_active: true,
        kind: ProtocolNoticeKind::ShipSelected,
    };
    let events = RefCell::new(Vec::new());
    let mut receive = |cx: &mut Cx<'_>, _: &mut Io<'_>, event| {
        assert_eq!(event, notice);
        events.borrow_mut().push(("notice", cx.world.activity()));
        cx.world.set_activity(cx.world.activity() + 1);
    };
    let mut polls = 0;
    {
        let mut driver = Driver::new(&mut cx, &mut io, &mut receive);
        driver.notice(notice);
        driver.wait(&mut |frame| {
            polls += 1;
            events.borrow_mut().push(("poll", polls));
            frame.notice(notice);
            polls < 2
        });
    }
    assert_eq!(cx.world.activity(), 3);
    assert_eq!(polls, 2);
    assert_eq!(*resets.borrow(), [false]);
    assert_eq!(
        *events.borrow(),
        [
            ("notice", 0),
            ("poll", 1),
            ("notice", 1),
            ("poll", 2),
            ("notice", 2)
        ]
    );
}

#[test]
fn protocol_run_resumes_after_a_nested_wait_on_the_same_scene() {
    let mut game = Game::new();
    let resets = Rc::new(RefCell::new(Vec::new()));
    game.kernel.install_input_runtime(Rc::new(Runtime {
        input: InputSession::default(),
        resets: resets.clone(),
    }));
    game.with_context(|cx| {
        let mut observer = Unobserved;
        let mut io = Io {
            observer: &mut observer,
        };
        let mut receive = |cx: &mut Cx<'_>, _: &mut Io<'_>, notice: ProtocolNotice| {
            cx.world
                .set_activity(cx.world.activity() + 1 + notice.player as u16);
        };
        let notice = |player| ProtocolNotice {
            player,
            battle_active: true,
            kind: ProtocolNoticeKind::ShipSelected,
        };
        let mut driver = Driver::new(cx, &mut io, &mut receive);
        driver.notice(notice(0));
        driver.run_input(|frame| {
            match frame.context().world.activity() {
                1 => frame.wait(&mut |poll| {
                    poll.notice(notice(1));
                    false
                }),
                3 => frame.notice(notice(0)),
                _ => panic!("unexpected scene activity"),
            }
            frame.context().world.activity() < 4
        });
        driver.notice(notice(1));
        assert_eq!(driver.context().world.activity(), 6);
    });
    assert_eq!(*resets.borrow(), [false, false]);
}
