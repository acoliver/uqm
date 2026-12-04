//! The element-loop owner and borrowed views needed while legacy code remains.

use super::table::ElementTable;

/// The context battle status drawing goes into. C drew ship statistics,
/// captain controls, the energy label and the death flash into its current
/// context, which `RedrawQueue` sets to the status context while it
/// processes the queue and to the space context while it draws, so work
/// done between queue passes draws into the space context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QueueContext {
    #[default]
    Status,
    Space,
}

pub struct Battle {
    pub(super) terminal_outcome: Option<super::RaceState>,
    pub zoom_out: i16,
    pub nth_frame: u16,
    pub max_zoom_out: i16,
    pub counters: [u8; 2],
    /// Access for synchronous hooks; the running match retains the session.
    pub net: Option<std::rc::Weak<dyn super::net::BattleNet>>,
    pub selection_frames: Option<[crate::graphics::drawable::ContextFrame; 2]>,
    pub queue_context: QueueContext,
}

impl Battle {
    pub fn initialize(&mut self, kernel: &mut super::record::Kernel) {
        kernel.begin_battle();
        self.terminal_outcome = None;
    }

    pub fn network(&self) -> std::rc::Rc<dyn super::net::BattleNet> {
        self.active_network()
            .unwrap_or_else(|| panic!("battle has no network session"))
    }

    pub fn active_network(&self) -> Option<std::rc::Rc<dyn super::net::BattleNet>> {
        self.net.as_ref().map(|net| {
            net.upgrade()
                .unwrap_or_else(|| panic!("battle network session outlived its match"))
        })
    }

    pub fn ship_lost(&mut self, side: usize) {
        self.counters[side] = self.counters[side].wrapping_sub(1);
    }

    pub fn new() -> Self {
        Self {
            terminal_outcome: None,
            zoom_out: 1 << 8,
            nth_frame: 0,
            max_zoom_out: 0,
            counters: [0; 2],
            net: None,
            selection_frames: None,
            queue_context: QueueContext::Status,
        }
    }
}

impl super::record::Kernel {
    #[inline]
    pub fn ships(
        &mut self,
        side: usize,
    ) -> super::link_queue::LinkQueue<'_, super::link_queue::Starship> {
        super::link_queue::LinkQueue::new(&mut self.races[side])
    }
    #[inline]
    pub fn ships_ref(
        &self,
        side: usize,
    ) -> super::link_queue::LinkView<'_, super::link_queue::Starship> {
        super::link_queue::LinkView::borrow(&self.races[side])
    }
    pub fn reset_ship_capacity(&mut self, side: usize, capacity: usize) {
        self.races[side].reset_capacity(capacity);
    }
    pub fn reset_element_capacity(&mut self, capacity: usize) {
        self.elements.reset_capacity(capacity);
    }
}

pub use crate::world::World;

pub struct Cx<'a> {
    pub b: &'a mut Battle,
    pub(crate) input_background: Option<&'a mut crate::input::FrameBackground<'a>>,
    pub world: &'a mut World,
    pub kernel: &'a mut super::record::Kernel,
    pub solar_flight: Option<&'a std::cell::Cell<Option<crate::world::generation::SolarFlight>>>,
    pub solar_frame: Option<crate::world::generation::SolarSnapshot>,
}

impl Cx<'_> {
    pub fn solar_geometry(&self) -> &crate::world::generation::SolarSnapshot {
        match &self.solar_frame {
            Some(frame) => frame,
            None => panic!("solar operation requires an admitted geometry frame"),
        }
    }

    /// Draw from the game's stream; contexts never copy or reseed it.
    #[inline]
    pub fn random(&mut self) -> u32 {
        self.world.random.next_random()
    }
    #[inline]
    pub fn kernel_mut(&mut self) -> &mut super::record::Kernel {
        self.kernel
    }
    #[inline]
    pub fn elements(&self) -> &ElementTable {
        &self.kernel.elements
    }
    #[inline]
    pub fn groups(&self) -> super::link_queue::LinkView<'_, crate::world::queues::Group, 32> {
        self.world.ip_groups_ref()
    }
}

impl<'a> Cx<'a> {
    pub fn new(
        b: &'a mut Battle,
        world: &'a mut World,
        kernel: &'a mut super::record::Kernel,
    ) -> Self {
        Self {
            b,
            world,
            kernel,
            input_background: None,
            solar_flight: None,
            solar_frame: None,
        }
    }

    pub fn with_input_background<'scope, R>(
        &'scope mut self,
        background: &'scope mut crate::input::FrameBackground<'scope>,
        call: impl FnOnce(&mut Cx<'_>) -> R,
    ) -> R {
        call(&mut Cx {
            b: self.b,
            world: self.world,
            kernel: self.kernel,
            input_background: Some(background),
            solar_flight: self.solar_flight,
            solar_frame: self.solar_frame,
        })
    }

    pub fn reborrow(&mut self) -> Cx<'_> {
        Cx {
            b: self.b,
            world: self.world,
            kernel: self.kernel,
            input_background: match &mut self.input_background {
                Some(background) => Some(&mut **background),
                None => None,
            },
            solar_flight: self.solar_flight,
            solar_frame: self.solar_frame,
        }
    }
}

impl crate::Game {
    /// Run `call` with a context over this game's owners and a fresh battle record.
    pub fn with_context<R>(&mut self, call: impl FnOnce(&mut Cx<'_>) -> R) -> R {
        let mut battle = Battle::new();
        call(&mut Cx::new(&mut battle, &mut self.world, &mut self.kernel))
    }
}

impl Cx<'_> {
    pub fn kernel(&mut self) -> *mut super::record::Kernel {
        &raw mut *self.kernel
    }
}

impl Default for Battle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::context::LoadedContext;

    #[test]
    fn status_drawing_follows_the_queue_context() {
        let mut game = crate::Game::new();
        let status = LoadedContext::create(&game.kernel.renderer, c"queue status");
        let space = LoadedContext::create(&game.kernel.renderer, c"queue space");
        game.kernel.status_context = Some(status.context());
        game.kernel.space_context = Some(space.context());
        game.with_context(|cx| {
            assert_eq!(cx.b.queue_context, QueueContext::Status);
            let current = |cx: &Cx<'_>| cx.queue_drawing_context().map(|lease| lease.context());
            assert_eq!(current(cx), Some(status.context()));
            cx.b.queue_context = QueueContext::Space;
            assert_eq!(current(cx), Some(space.context()));
            cx.kernel.space_context = None;
            assert!(current(cx).is_none());
        });
    }
}
