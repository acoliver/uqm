//! Explicit presentation services for engine-owned battle primitives.
use super::record::ShipInfoRecord;
use super::views::FrameSelection;
use super::{Cx, ElementId, ShipId};
use crate::graphics::geometry::{Point, Rect};

pub trait PrimitiveServices {
    /// Draw a committed crew/energy change from the levels it replaced.
    fn draw_statistics(
        &self,
        cx: &Cx<'_>,
        ship: ShipId,
        before: ShipInfoRecord,
        deltas: (i16, i16),
    );
    fn init_ship_status(&self, cx: &mut Cx<'_>, ship: ShipId, clip: Option<Rect>);
    fn silhouette_at(
        &self,
        cx: &mut Cx<'_>,
        source: ElementId,
        origin: Point,
        frame: FrameSelection,
        flags: u8,
    );
}

/// The arena an admitted battle runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arena {
    /// Hyperspace: the flagship alone, against encounters.
    Hyperspace,
    /// Both fleets in space.
    Fleets,
}

/// Application-supplied arena setup and teardown, borrowing the active battle
/// owner. Setup returns `None` when the arena's resources cannot be admitted.
#[derive(Clone, Copy)]
pub struct ShipLifecycle {
    pub init: fn(&mut Cx<'_>) -> Option<Arena>,
    pub uninit: fn(&mut Cx<'_>),
}
/// Application-supplied game options menu, entered from battle and hyperspace
/// menus; returns whether the caller's menu continues.
pub type OptionsMenu = fn(&mut Cx<'_>, &mut crate::observe::Io<'_>) -> bool;

impl crate::Kernel {
    pub fn install_options_menu(&mut self, menu: OptionsMenu) {
        self.services.options_menu = Some(menu);
    }

    pub fn install_ship_lifecycle(&mut self, lifecycle: ShipLifecycle) {
        self.services.ship_lifecycle = Some(lifecycle);
    }

    pub fn ship_lifecycle(&self) -> ShipLifecycle {
        self.services
            .ship_lifecycle
            .unwrap_or_else(|| panic!("battle ship lifecycle was not installed"))
    }

    pub fn install_primitive_services(&mut self, services: &'static dyn PrimitiveServices) {
        self.services.primitive_services = Some(services);
    }
    pub fn primitive_services(&self) -> &'static dyn PrimitiveServices {
        self.services
            .primitive_services
            .unwrap_or_else(|| panic!("battle primitive services were not installed"))
    }
}
impl Cx<'_> {
    pub fn options_menu(&mut self, io: &mut crate::observe::Io<'_>) -> bool {
        let menu = self
            .kernel
            .services
            .options_menu
            .unwrap_or_else(|| panic!("game options menu was not installed"));
        menu(self, io)
    }
    pub fn draw_statistics(&self, ship: ShipId, before: ShipInfoRecord, deltas: (i16, i16)) {
        self.kernel
            .primitive_services()
            .draw_statistics(self, ship, before, deltas);
    }
    pub fn init_ship_status(&mut self, ship: ShipId, clip: Option<Rect>) {
        self.kernel
            .primitive_services()
            .init_ship_status(self, ship, clip);
    }
    pub fn silhouette_at(
        &mut self,
        source: ElementId,
        origin: Point,
        frame: FrameSelection,
        flags: u8,
    ) {
        self.kernel
            .primitive_services()
            .silhouette_at(self, source, origin, frame, flags);
    }
    pub fn silhouette(
        &mut self,
        source: ElementId,
        frame: crate::battle::views::FrameSelection,
        flags: u8,
    ) {
        self.silhouette_at(source, Point { x: 0, y: 0 }, frame, flags);
    }
    pub fn silhouette_frame(&mut self, id: ElementId, frame: FrameSelection, flags: u8) {
        self.silhouette(id, frame, flags);
    }
    pub fn set_star_image(&mut self, id: ElementId) {
        use crate::battle::views::{Frames, SharedFrames};
        let frames = Frames::retain_shared(
            &self.kernel.renderer,
            SharedFrames::Stars,
            std::slice::from_ref(&self.kernel.stars_in_space),
        );
        let frame = self.retreat_frame(frames.view(0));
        self.set_frame(id, false, frame);
        self.set_frames(id, false, frames);
    }
    pub fn set_blast_frames(&mut self, id: ElementId) {
        use crate::battle::views::{Frames, SharedFrames};
        let frames = Frames::retain_shared(
            &self.kernel.renderer,
            SharedFrames::Blast,
            &self.kernel.blast,
        );
        self.set_frames(id, false, frames);
    }
    pub fn planet_frames(&self) -> crate::battle::views::Frames {
        crate::battle::views::Frames::retain_shared(
            &self.kernel.renderer,
            crate::battle::views::SharedFrames::Planet,
            &self.kernel.planet,
        )
    }
    pub fn game_sound(&mut self, index: u16, source: ElementId) {
        let sound = self
            .kernel
            .game_sounds
            .as_ref()
            .map(|bank| bank.clip(index));
        self.kernel.sounds.push(sound, Some(source));
    }

    pub fn delta_energy(&mut self, id: ElementId, delta: i16) -> bool {
        super::statistics::delta_energy(self, id, delta)
    }
    pub fn delta_crew(&mut self, id: ElementId, delta: i16) -> bool {
        super::statistics::delta_crew(self, id, delta)
    }
    pub fn missile(&mut self, value: &mut super::views::Missile) -> Option<ElementId> {
        super::weapon::initialize_missile(self, value)
    }
    pub fn laser(&mut self, value: &mut super::views::Laser) -> Option<ElementId> {
        super::weapon::initialize_laser(self, value)
    }
    pub fn weapon_collision(
        &mut self,
        a: ElementId,
        pa: &mut Point,
        b: ElementId,
        pb: &mut Point,
    ) -> Option<ElementId> {
        super::weapon::weapon_collision(self, a, pa, b, pb)
    }
}
