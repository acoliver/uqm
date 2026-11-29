//! Persistent gameplay resources and pools owned by Game.
pub mod diagnostics;
mod display;
mod gravity_well;
pub mod lander_resources;
mod navigation_resources;
pub use navigation_resources::NavigationLoadError;
mod pilot_flash;
pub mod planet_animation;
pub mod roster_flash;
pub mod solar_resources;
mod space_resources;
use super::battle::{
    kernel::{Channels, SoundQueue, StarPlane},
    link_queue::RacePool,
    ShipId,
};
use crate::graphics::geometry::Point;
pub use pilot_flash::{PilotFlash, PilotUpdate};

#[derive(Default)]
pub struct SisHighlight {
    pub context: std::cell::RefCell<Option<crate::graphics::highlight::ScheduledHighlight>>,
}
impl SisHighlight {
    pub fn pre_update_flash_rect(&self) {
        if let Some(current) = self.context.borrow_mut().as_mut() {
            current.pre_update();
        }
    }

    pub fn post_update_flash_rect(&self) {
        if let Some(current) = self.context.borrow_mut().as_mut() {
            current.post_update();
        }
    }

    pub fn pause_flash(&self) {
        if let Some(current) = self.context.borrow_mut().as_mut() {
            current.pause();
        }
    }

    pub fn continue_flash(&self) {
        if let Some(current) = self.context.borrow_mut().as_mut() {
            current.resume();
        }
    }
}

pub struct StarMapFlash {
    color: u8,
    delta: i32,
    next_time: u32,
}
impl Default for StarMapFlash {
    fn default() -> Self {
        Self {
            color: 0,
            delta: -2,
            next_time: 0,
        }
    }
}
impl StarMapFlash {
    pub fn advance(&mut self, mut now: impl FnMut() -> u32) -> Option<u8> {
        if now() < self.next_time {
            return None;
        }
        self.next_time = now().wrapping_add(840 / 16);
        if self.color == 0 || self.color == 0x1a {
            self.delta = -self.delta;
        }
        self.color = self.color.wrapping_add(self.delta as u8);
        Some(self.color)
    }
}

#[derive(Default)]
pub(crate) struct KernelServices {
    pub(crate) race_services: Option<&'static dyn crate::battle::race_services::RaceServices>,
    pub(crate) primitive_services: Option<&'static dyn crate::battle::services::PrimitiveServices>,
    pub(crate) ship_lifecycle: Option<crate::battle::services::ShipLifecycle>,
    pub(crate) options_menu: Option<crate::battle::services::OptionsMenu>,
    pub(crate) input_runtime: Option<std::rc::Rc<dyn super::input::InputRuntime>>,
    pub(crate) save_slots: Option<crate::save::slots::SaveSlots>,
}

#[derive(Default)]
struct KernelAssets {
    #[cfg(not(test))]
    battle_font: Option<crate::graphics::font::LoadedFont>,
    #[cfg(not(test))]
    tiny_font_owner: Option<crate::graphics::font::LoadedFont>,
    #[cfg(not(test))]
    micro_font_owner: Option<crate::graphics::font::LoadedFont>,
    game_text: Option<crate::strings::owned_table::LoadedTextTable>,
    navigation: navigation_resources::NavigationResources,
    #[cfg(not(test))]
    menu_sound_bank: Option<crate::sound::owned_bank::LoadedSoundBank>,
}

pub struct Kernel {
    /// The game's renderer: the contexts, fonts and frames named below
    /// resolve through it.
    pub renderer: crate::graphics::renderer::Renderer,
    content: Option<crate::resource::Content>,
    pub(crate) services: KernelServices,
    pub diagnostics: diagnostics::Diagnostics,
    pub configuration: crate::configuration::Configuration,
    pub player_control: [u8; 2],
    pub screen_context: Option<crate::graphics::context::ContextId>,
    pub space_context: Option<crate::graphics::context::ContextId>,
    pub status_context: Option<crate::graphics::context::ContextId>,
    pub off_screen_context: Option<crate::graphics::context::ContextId>,
    pub screen_width: i16,
    pub screen_height: i16,
    pub screen: crate::graphics::drawable::FrameId,
    pub star_con_font: Option<crate::graphics::font::FontId>,
    pub micro_font: Option<crate::graphics::font::FontId>,
    assets: KernelAssets,
    pub tiny_font: Option<crate::graphics::font::FontId>,
    pub activity_frame: crate::graphics::drawable::FrameId,
    pub last_save_slot: u8,
    pub naming_callback: Option<fn(&Kernel, &crate::World, i32)>,
    pub status_message_mode: u32,
    pub star_map_flash: StarMapFlash,
    pub lander_resources: Option<lander_resources::LanderResources>,
    pub solar_presentation: solar_resources::SolarPresentation,
    pub pilot_flash: std::cell::RefCell<PilotFlash>,
    pub roster_flash: roster_flash::RosterFlash,
    pub device_observation: crate::observe::DeviceObservation,
    /// The observing run's sink; absent unless a run observes this game.
    pub(crate) trace: crate::collections::observation::Sink,
    pub planet_animation: std::rc::Rc<planet_animation::PlanetAnimation>,
    pub instant_move: bool,
    pub sis_highlight: std::rc::Rc<SisHighlight>,
    pub comm_scope_buffer:
        std::rc::Rc<std::cell::OnceCell<Option<crate::graphics::drawable::LoadedDrawable>>>,
    pub status_frame: crate::graphics::drawable::FrameId,
    pub flag_stat_frame: crate::graphics::drawable::FrameId,
    pub misc_data_frame: crate::graphics::drawable::FrameId,
    pub font_grad_frame: crate::graphics::drawable::FrameId,
    pub using_speech: u32,
    pub radar_context: Option<crate::graphics::context::ContextId>,
    pub play_frame: crate::graphics::drawable::FrameId,
    pub stars_in_space: crate::graphics::drawable::FrameId,
    pub asteroid: [crate::graphics::drawable::FrameId; 3],
    pub blast: [crate::graphics::drawable::FrameId; 3],
    pub explosion: [crate::graphics::drawable::FrameId; 3],
    pub planet: [crate::graphics::drawable::FrameId; 3],
    pub space_init_count: u8,
    pub ships_initialized: bool,
    pub hyperstars: [crate::graphics::drawable::FrameId; 3],
    pub cmaps: [Option<crate::graphics::palette_cycle::PaletteCycle>; 2],
    pub hyperspace_ship_hooks: (
        Option<crate::battle::ElementHook>,
        Option<crate::battle::ElementHook>,
    ),
    pub portal_point: Point,
    pub(super) elements: super::battle::ElementTable,
    pub(super) races: [RacePool; 2],
    ship_reset_pending: bool,
    battle_active: bool,
    pub display: super::battle::display::DisplayPool,
    pub master_queue: super::battle::kernel::MasterCatalog,
    pub player_input: [Option<crate::battle::input::InputContext>; 2],
    pub instant_victory: u32,
    pub battle_music: Option<crate::sound::resource_types::LoadedMusic>,
    pub ditty_playing: u32,
    pub winner: Option<ShipId>,
    pub status_offsets: [i16; 2],
    pub game_sounds: Option<crate::sound::owned_bank::LoadedSoundBank>,
    pub sounds: SoundQueue,
    pub channels: std::rc::Rc<std::cell::RefCell<Channels>>,
    pub space_origin: Point,
    pub star_planes: Box<[StarPlane; 3]>,
}
impl Kernel {
    pub fn admit_content(&mut self, content: crate::resource::Content) {
        self.content = Some(content);
    }
    pub fn retire_run_content(&mut self) {
        self.assets = KernelAssets::default();
        self.content = None;
    }
    pub fn admitted_content(&self) -> Option<crate::resource::Content> {
        self.content.clone()
    }
    pub fn content(&self) -> crate::resource::Content {
        self.content
            .clone()
            .unwrap_or_else(|| panic!("content not admitted"))
    }
    /// The observing run's sink, absent unless one was installed.
    pub fn trace(&self) -> &crate::collections::observation::Sink {
        &self.trace
    }
    /// Lend a run's sink to this game and its graphics session.
    pub fn install_trace(&mut self, trace: crate::collections::observation::Sink) {
        self.renderer.install_trace(trace.clone());
        self.trace = trace;
    }
    /// Record from here on, keeping a sink the run already lent.
    pub fn ensure_trace(&mut self) -> &crate::collections::observation::Sink {
        if !self.trace.is_recording() {
            self.install_trace(crate::collections::observation::Sink::recording());
        }
        &self.trace
    }
    pub fn install_game_text(&mut self, text: crate::strings::owned_table::LoadedTextTable) {
        self.assets.game_text = Some(text);
    }
    #[cfg(not(test))]
    pub fn install_menu_sounds(&mut self, bank: crate::sound::owned_bank::LoadedSoundBank) {
        self.assets.menu_sound_bank = Some(bank);
    }
    #[cfg(not(test))]
    pub fn menu_sound_bank(&self) -> Option<crate::sound::owned_bank::LoadedSoundBank> {
        self.assets.menu_sound_bank.clone()
    }
    #[cfg(not(test))]
    pub fn release_menu_sounds(&mut self) {
        self.assets.menu_sound_bank = None;
    }
    pub fn game_text_table(&self) -> crate::strings::owned_table::LoadedTextTable {
        self.assets
            .game_text
            .clone()
            .unwrap_or_else(|| panic!("game text not loaded"))
    }

    pub fn game_text(&self, index: usize) -> &std::ffi::CStr {
        self.game_text_entry(index).unwrap_or(c"")
    }
    pub fn game_text_entry(&self, index: usize) -> Option<&std::ffi::CStr> {
        self.assets
            .game_text
            .as_ref()
            .unwrap_or_else(|| panic!("game text not loaded"))
            .text(index)
    }
    #[cfg(not(test))]
    pub fn install_micro_font(&mut self, font: crate::graphics::font::LoadedFont) {
        self.micro_font = Some(font.font());
        self.assets.micro_font_owner = Some(font);
    }
    #[cfg(not(test))]
    pub fn micro_font_lease(&self) -> Option<crate::graphics::font::FontLease> {
        self.assets
            .micro_font_owner
            .as_ref()
            .map(|font| font.lease())
    }
    #[cfg(not(test))]
    pub fn release_encounter_text(&mut self) {
        self.micro_font = None;
        self.assets.micro_font_owner = None;
        self.assets.game_text = None;
    }
    #[cfg(not(test))]
    pub fn install_battle_font(&mut self, font: crate::graphics::font::LoadedFont) {
        self.star_con_font = Some(font.font());
        self.assets.battle_font = Some(font);
    }

    #[cfg(not(test))]
    pub fn battle_font(&self) -> Option<crate::graphics::font::FontLease> {
        self.assets.battle_font.as_ref().map(|font| font.lease())
    }

    #[cfg(not(test))]
    pub fn release_battle_font(&mut self) {
        self.star_con_font = None;
        self.assets.battle_font = None;
    }

    #[cfg(not(test))]
    pub fn install_tiny_font(&mut self, font: crate::graphics::font::LoadedFont) {
        self.tiny_font = Some(font.font());
        self.assets.tiny_font_owner = Some(font);
    }

    #[cfg(not(test))]
    pub fn tiny_font_lease(&self) -> Option<crate::graphics::font::FontLease> {
        self.assets
            .tiny_font_owner
            .as_ref()
            .map(|font| font.lease())
    }

    #[cfg(not(test))]
    pub fn release_tiny_font(&mut self) {
        self.tiny_font = None;
        self.assets.tiny_font_owner = None;
    }

    pub fn begin_battle(&mut self) {
        assert!(!self.battle_active, "nested battle session");
        self.battle_active = true;
    }

    pub fn finish_battle(&mut self) {
        assert!(self.battle_active, "battle session was not started");
        self.battle_active = false;
    }

    pub fn request_ship_reset(&mut self) {
        for side in 0..2 {
            let mut ships = self.ships(side);
            while let Some(id) = ships.head() {
                ships.remove(id);
            }
        }
        self.ship_reset_pending = true;
        if !self.battle_active {
            self.complete_ship_reset();
        }
    }

    pub fn complete_ship_reset(&mut self) {
        if self.ship_reset_pending {
            for pool in &mut self.races {
                pool.reinit();
            }
            self.ship_reset_pending = false;
        }
    }

    pub fn new() -> Self {
        Self {
            renderer: crate::graphics::renderer::Renderer::new(),
            content: None,
            services: KernelServices::default(),
            diagnostics: diagnostics::Diagnostics::default(),
            configuration: crate::configuration::Configuration::default(),
            player_control: [0; 2],
            screen_context: None,
            space_context: None,
            status_context: None,
            off_screen_context: None,
            screen_width: 0,
            screen_height: 0,
            screen: crate::graphics::drawable::FrameId::NULL,
            star_con_font: None,
            micro_font: None,
            assets: KernelAssets::default(),
            tiny_font: None,
            activity_frame: crate::graphics::drawable::FrameId::NULL,
            last_save_slot: 0,
            naming_callback: None,
            status_message_mode: 1,
            star_map_flash: StarMapFlash::default(),
            lander_resources: None,
            solar_presentation: Default::default(),
            pilot_flash: std::cell::RefCell::default(),
            roster_flash: roster_flash::RosterFlash::default(),
            device_observation: crate::observe::DeviceObservation::default(),
            trace: crate::collections::observation::Sink::default(),
            planet_animation: std::rc::Rc::default(),
            instant_move: false,
            sis_highlight: std::rc::Rc::new(SisHighlight::default()),
            comm_scope_buffer: Default::default(),
            status_frame: crate::graphics::drawable::FrameId::NULL,
            flag_stat_frame: crate::graphics::drawable::FrameId::NULL,
            misc_data_frame: crate::graphics::drawable::FrameId::NULL,
            font_grad_frame: crate::graphics::drawable::FrameId::NULL,
            using_speech: 0,
            radar_context: None,
            play_frame: crate::graphics::drawable::FrameId::NULL,
            stars_in_space: crate::graphics::drawable::FrameId::NULL,
            asteroid: [crate::graphics::drawable::FrameId::NULL; 3],
            blast: [crate::graphics::drawable::FrameId::NULL; 3],
            explosion: [crate::graphics::drawable::FrameId::NULL; 3],
            planet: [crate::graphics::drawable::FrameId::NULL; 3],
            space_init_count: 0,
            ships_initialized: false,
            hyperstars: [crate::graphics::drawable::FrameId::NULL; 3],
            cmaps: [None, None],
            hyperspace_ship_hooks: (None, None),
            portal_point: Point { x: 0, y: 0 },
            elements: super::battle::ElementTable::with_capacity(150),
            races: std::array::from_fn(|side| RacePool::with_capacity(side as u8, 0)),
            ship_reset_pending: false,
            battle_active: false,
            display: super::battle::display::DisplayPool::new(),
            master_queue: super::battle::kernel::MasterCatalog::new(),
            player_input: [None, None],
            instant_victory: 0,
            battle_music: None,
            ditty_playing: 0,
            winner: None,
            status_offsets: [0; 2],
            game_sounds: None,
            sounds: SoundQueue::new(),
            channels: std::rc::Rc::new(std::cell::RefCell::new(Channels::new())),
            space_origin: Point { x: 0, y: 0 },
            star_planes: Box::new([30, 60, 90].map(StarPlane::new)),
        }
    }
}

impl super::battle::Cx<'_> {
    #[cfg(not(test))]
    pub fn race_pool(&self, side: usize) -> &RacePool {
        &self.kernel.races[side]
    }
}

impl Kernel {
    pub fn set_status_message_mode(&mut self, mode: u32) -> u32 {
        std::mem::replace(&mut self.status_message_mode, mode)
    }
}

impl Default for Kernel {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod default_tests {
    use super::*;

    #[test]
    fn default_constructed_owner_has_initial_state() {
        let mut kernel = Kernel::default();
        assert_eq!(kernel.space_init_count, 0);
        assert!(kernel.player_input.iter().all(Option::is_none));
        assert!(kernel.display.order().is_empty());
        assert_eq!(kernel.display.alloc(), Some(0));
    }

    #[test]
    fn status_mode_is_local_to_the_retained_kernel_and_can_be_restored() {
        let mut kernel = Kernel::new();
        let other = Kernel::new();
        assert_eq!(kernel.status_message_mode, 1);
        let previous = kernel.set_status_message_mode(2);
        assert_eq!(previous, 1);
        assert_eq!(other.status_message_mode, 1);
        assert_eq!(kernel.set_status_message_mode(previous), 2);
        assert_eq!(kernel.status_message_mode, 1);
    }
}

#[cfg(test)]
mod map_flash_tests {
    use super::StarMapFlash;

    #[test]
    fn phase_and_deadline_survive_visits_but_belong_to_one_kernel() {
        let mut flash = StarMapFlash::default();
        let mut samples = [10, 12].into_iter();
        assert_eq!(
            flash.advance(|| samples.next().expect("only two samples on advancement")),
            Some(2)
        );
        assert_eq!(flash.next_time, 64);
        let mut checks = 0;
        assert_eq!(
            flash.advance(|| {
                checks += 1;
                63
            }),
            None
        );
        assert_eq!(checks, 1);
        assert_eq!(flash.advance(|| 64), Some(4));
        assert_eq!(flash.next_time, 116);
        for expected in (6..=26).step_by(2).chain((0..=24).rev().step_by(2)) {
            let now = flash.next_time;
            assert_eq!(flash.advance(|| now), Some(expected));
        }
        let now = flash.next_time;
        assert_eq!(flash.advance(|| now), Some(2));
        assert_eq!(StarMapFlash::default().advance(|| 0), Some(2));
    }
}
