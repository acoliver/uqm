//! Protocol work borrows a live scene, including its nested input frames.
use uqm_engine::battle::net::ProtocolNoticeKind;
use uqm_engine::{
    battle::{
        net::{ProtocolDriver, ProtocolNotice, ProtocolPoll},
        Cx,
    },
    observe::Io,
};

type NoticeHandler<'a> = dyn FnMut(&mut Cx<'_>, &mut Io<'_>, ProtocolNotice) + 'a;

pub(crate) struct Driver<'a, 'cx, 'io> {
    cx: &'a mut Cx<'cx>,
    io: &'a mut Io<'io>,
    notices: Option<&'a mut NoticeHandler<'a>>,
}

impl<'a, 'cx, 'io> Driver<'a, 'cx, 'io> {
    pub(crate) fn new(
        cx: &'a mut Cx<'cx>,
        io: &'a mut Io<'io>,
        notices: &'a mut NoticeHandler<'a>,
    ) -> Self {
        Self {
            cx,
            io,
            notices: Some(notices),
        }
    }

    pub(crate) fn battle(cx: &'a mut Cx<'cx>, io: &'a mut Io<'io>) -> Self {
        Self {
            cx,
            io,
            notices: None,
        }
    }

    pub(crate) fn context(&mut self) -> &mut Cx<'cx> {
        self.cx
    }

    pub(crate) fn parts(&mut self) -> (&mut Cx<'cx>, &mut Io<'io>) {
        (self.cx, self.io)
    }

    pub(crate) fn run_input(&mut self, mut step: impl FnMut(&mut Driver<'_, '_, '_>) -> bool) {
        let notices = &mut self.notices;
        self.cx.run_input(self.io, false, |cx, io| {
            let mut frame = match notices {
                Some(handler) => Driver::new(cx, io, &mut **handler),
                None => Driver::battle(cx, io),
            };
            step(&mut frame)
        });
    }
}

impl ProtocolDriver for Driver<'_, '_, '_> {
    fn notice(&mut self, notice: ProtocolNotice) {
        match &mut self.notices {
            Some(handler) => handler(self.cx, self.io, notice),
            None => battle_notice(self.cx, self.io, notice),
        }
    }

    fn wait(&mut self, poll: &mut ProtocolPoll<'_>) {
        self.run_input(|frame| poll(frame));
    }

    fn renderer(&self) -> &uqm_engine::graphics::renderer::Renderer {
        &self.cx.kernel.renderer
    }
    fn reseed(&mut self, seed: u32) {
        self.cx.world.random.reseed(seed);
    }
}

pub(crate) fn feedback(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    notice: ProtocolNotice,
    mut status: impl FnMut(&mut Cx<'_>, &[u8]),
) {
    use ProtocolNoticeKind::*;
    let index = match notice.kind {
        Connected => Some(if notice.player == 0 { 8 } else { 9 }),
        Error => Some(if notice.player == 0 { 10 } else { 11 }),
        Closed => Some(if notice.player == 0 { 12 } else { 13 }),
        Abort(reason) if reason < 4 => Some(25 + reason as usize),
        Abort(_) => None,
        Reset {
            reason: 2,
            remote: false,
        } => return,
        Reset { reason, .. } => (reason < 3).then_some(29 + reason as usize),
        ShipSelected => {
            crate::ui::settings::play_menu_sound(cx.kernel, cx.world, 1);
            return;
        }
    };
    if let Some(index) = index {
        let message = cx
            .kernel
            .game_text(crate::starbase::ids::NETMELEE_STRING_BASE as usize + index)
            .to_vec();
        if notice.battle_active || matches!(notice.kind, Abort(_)) {
            crate::ui::confirm::do_popup_window(cx, io, &message);
        } else {
            status(cx, &message);
        }
    }
    if matches!(notice.kind, Connected) {
        crate::ui::settings::play_menu_sound(cx.kernel, cx.world, 3);
    }
    if matches!(notice.kind, Reset { .. }) {
        cx.world.set_activity(
            cx.world.activity() | uqm_engine::world::activity::activity_flags::CHECK_ABORT,
        );
    }
}

fn battle_notice(cx: &mut Cx<'_>, io: &mut Io<'_>, notice: ProtocolNotice) {
    feedback(cx, io, notice, |_, _| {
        panic!("a battle protocol notice requested menu status: {notice:?}")
    });
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
