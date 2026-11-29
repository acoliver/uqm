//! Campaign state owned by one game-thread lifecycle.

#[cfg(test)]
mod catalog_tests;
pub mod generation;
pub mod planet;
#[cfg(test)]
mod space_tests;

use crate::battle::schema::GameRecord;
pub const MUSIC_DISABLED: u8 = 8;
pub const SOUND_DISABLED: u8 = 16;

pub mod activity;
pub mod campaign;
pub mod fleet;
pub mod fuel;
pub mod new_game;
pub mod planet_info;
pub mod queues;
pub mod state_file;
pub mod story;
use self::{state_file::StateFileManager, story::StoryState};
use crate::battle::link_queue::{LinkQueue, LinkView};
use queues::CampaignQueues;
use queues::{Encounter, Fleet, Fragment, Group};

#[derive(Clone, Copy, Default)]
pub struct WorldData {
    pub flagship: SisState,
    pub game: GameRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StarId(pub usize);

#[cfg(not(test))]
pub struct FuelDistance {
    pub dx: u16,
    pub dy: u16,
    pub extra: u16,
    pub ticks: u8,
}

pub struct World {
    pub last_encounter_group: u8,
    #[cfg(not(test))]
    pub hyper_distance: FuelDistance,
    activity: activity::ActivityState,
    pub data: WorldData,
    pub next_activity: u16,
    pub last_activity: u16,
    pub queues: CampaignQueues,
    pub clock: super::clock::CampaignCalendar,
    pub story: Option<StoryState>,
    pub files: StateFileManager,
    catalog: Option<std::rc::Rc<std::borrow::Cow<'static, [CStarDesc; CATALOG_LEN]>>>,
    pub current_star: Option<StarId>,
    pub encounter_race: i16,
    pub encounter_group: u8,
    campaign_probe: Option<crate::battle::access::CampaignProbeAssets>,
    fleet_resources:
        std::collections::BTreeMap<u32, crate::battle::link_queue::ShipPickerResources>,
    /// The one gameplay stream: restart and peer seeds, captains, selection,
    /// tactical draws and checksum reads all use it in their original order.
    pub random: crate::math::RandomContext,
    /// Last Pkunk insult, shared by every Pkunk ship of this game.
    pub last_pkunk_sound: u16,
}

impl World {
    pub fn retain_campaign_probe(&mut self, assets: crate::battle::access::CampaignProbeAssets) {
        assert!(
            self.campaign_probe.is_none(),
            "campaign probe already loaded"
        );
        self.campaign_probe = Some(assets);
    }

    pub fn campaign_resource_counts(&self) -> (usize, usize) {
        (
            usize::from(self.campaign_probe.is_some()),
            self.fleet_resources.len(),
        )
    }

    pub fn release_campaign_probe(&mut self) {
        self.campaign_probe = None;
    }

    pub fn retain_fleet_resources(
        &mut self,
        species: u32,
        resources: crate::battle::link_queue::ShipPickerResources,
    ) {
        self.fleet_resources.insert(species, resources);
    }

    pub fn fleet_resources(&self, species: u32) -> crate::battle::link_queue::ShipPickerResources {
        self.fleet_resources
            .get(&species)
            .unwrap_or_else(|| panic!("species {species} has no retained fleet resources"))
            .clone()
    }

    pub fn clear_fleet_resources(&mut self) {
        self.fleet_resources.clear();
    }
    #[cfg(not(test))]
    pub fn play_sound_effect(
        &self,
        sound: &crate::sound::owned_bank::SoundClip,
        channel: usize,
        position: crate::sound::types::SoundPosition,
        object: usize,
        priority: u8,
    ) {
        if self.data.game.glob_flags & SOUND_DISABLED == 0 {
            crate::sound::heart_ffi::set_channel_volume(
                channel as u32,
                crate::sound::types::MAX_VOLUME >> 1,
                i32::from(priority),
            );
            sound.play(channel, position, object, priority);
        }
    }

    pub fn new() -> Self {
        Self {
            activity: activity::ActivityState::new(0),
            campaign_probe: None,
            fleet_resources: std::collections::BTreeMap::new(),
            data: WorldData::default(),
            next_activity: 0,
            last_activity: 0,
            last_encounter_group: 0,
            queues: CampaignQueues::new(),
            clock: super::clock::CampaignCalendar::new(),
            #[cfg(not(test))]
            hyper_distance: FuelDistance {
                dx: 0,
                dy: 0,
                extra: 0,
                ticks: 1,
            },
            story: None,
            files: StateFileManager::new(),
            catalog: None,
            current_star: None,
            encounter_race: 0,
            encounter_group: 0,
            random: crate::math::RandomContext::with_seed(crate::math::INITIAL_SEED),
            last_pkunk_sound: 0,
        }
    }

    pub fn avail_races(&mut self) -> LinkQueue<'_, Fleet, 24> {
        LinkQueue::from_pool(&mut self.queues.avail_races)
    }
    pub fn avail_races_ref(&self) -> LinkView<'_, Fleet, 24> {
        LinkView::borrow_pool(&self.queues.avail_races)
    }
    pub fn built_ships(&mut self) -> LinkQueue<'_, Fragment, 12> {
        LinkQueue::from_pool(&mut self.queues.built_ships)
    }
    pub fn built_ships_ref(&self) -> LinkView<'_, Fragment, 12> {
        LinkView::borrow_pool(&self.queues.built_ships)
    }
    pub fn npc_built_ships(&mut self) -> LinkQueue<'_, Fragment, 14> {
        LinkQueue::from_pool(&mut self.queues.npc_built_ships)
    }
    pub fn npc_built_ships_ref(&self) -> LinkView<'_, Fragment, 14> {
        LinkView::borrow_pool(&self.queues.npc_built_ships)
    }
    /// Clone `template` into the NPC queue, naming its captain from this game's stream.
    pub fn clone_npc_ship(
        &mut self,
        template: &queues::FleetInfo,
        race: u8,
        crew: u16,
    ) -> Option<crate::battle::link_queue::LinkId<Fragment>> {
        let random = &mut self.random;
        let mut ships: LinkQueue<'_, Fragment, 14> =
            LinkQueue::from_pool(&mut self.queues.npc_built_ships);
        ships.clone_fragment(template, race, crew, || fleet::captain_name(random))
    }
    /// Clone `template` into the escort queue, naming its captain from this game's stream.
    pub fn clone_escort(
        &mut self,
        template: &queues::FleetInfo,
        race: u8,
        crew: u16,
    ) -> Option<crate::battle::link_queue::LinkId<Fragment>> {
        let random = &mut self.random;
        let mut ships: LinkQueue<'_, Fragment, 12> =
            LinkQueue::from_pool(&mut self.queues.built_ships);
        ships.clone_fragment(template, race, crew, || fleet::captain_name(random))
    }
    pub fn ip_groups(&mut self) -> LinkQueue<'_, Group, 32> {
        LinkQueue::from_pool(&mut self.queues.ip_groups)
    }
    pub fn ip_groups_ref(&self) -> LinkView<'_, Group, 32> {
        LinkView::borrow_pool(&self.queues.ip_groups)
    }
    pub fn encounters(&mut self) -> LinkQueue<'_, Encounter, 16> {
        LinkQueue::from_pool(&mut self.queues.encounters)
    }
    pub fn encounters_ref(&self) -> LinkView<'_, Encounter, 16> {
        LinkView::borrow_pool(&self.queues.encounters)
    }

    pub fn activity(&self) -> u16 {
        self.activity.activity()
    }
    pub fn set_activity(&mut self, activity: u16) {
        self.activity.set_activity(activity);
    }

    pub fn activity_snapshot(&self) -> activity::ActivitySnapshot {
        self.activity.snapshot()
    }
    pub fn acknowledge_activity(&mut self, seen: activity::ActivitySnapshot, flags: u16) {
        self.activity.acknowledge(seen, flags);
    }

    pub fn activity_control(&self) -> activity::ActivityControl {
        self.activity.control()
    }

    pub fn story_value(&self, key: StoryKey) -> Option<u8> {
        self.story.as_ref().map(|story| story.get(key) as u8)
    }

    pub fn story_state(&self, key: StoryKey) -> u32 {
        self.story_value(key).map_or(0, u32::from)
    }

    /// HyperSpace activity, on either the hyperspace or the quasispace side.
    pub fn in_hqspace(&self) -> bool {
        self.activity() as u8 == activity::ActivityKind::InHyperspace as u8
    }

    pub fn in_hyper_space(&self) -> bool {
        self.in_hqspace() && self.story_state(StoryKey::ARILOU_SPACE_SIDE) <= 1
    }

    pub fn in_quasi_space(&self) -> bool {
        self.in_hqspace() && self.story_state(StoryKey::ARILOU_SPACE_SIDE) > 1
    }

    pub fn set_story_state(&mut self, key: StoryKey, value: u32) {
        if let Some(story) = self.story.as_mut() {
            story.set(key, value);
        }
    }

    pub fn flagship_config(&self) -> crate::battle::views::FlagshipConfig {
        let state = self.data.flagship;
        crate::battle::views::FlagshipConfig {
            modules: state.module_slots,
            drives: state.drive_slots,
            jets: state.jet_slots,
            crew: state.crew_enlisted,
            fuel: state.fuel_on_board,
            position: (state.log_x, state.log_y),
            hyperspace: self.activity() as u8 == IN_HYPERSPACE as u8,
        }
    }

    pub fn set_flagship_crew(&mut self, crew: u16) {
        self.data.flagship.crew_enlisted = crew;
    }

    pub fn set_planet_name(&mut self, text: &std::ffi::CStr) {
        let name = &mut self.data.flagship.planet_name;
        let text = text.to_bytes();
        let length = text.len().min(name.len() - 1);
        name.fill(0);
        name[..length].copy_from_slice(&text[..length]);
    }

    pub fn set_catalog(&mut self, catalog: std::borrow::Cow<'static, [CStarDesc; CATALOG_LEN]>) {
        self.current_star = None;
        self.catalog = Some(std::rc::Rc::new(catalog));
    }

    pub fn catalog(&self) -> &[CStarDesc; CATALOG_LEN] {
        self.catalog
            .as_ref()
            .map(|catalog| catalog.as_ref().as_ref())
            .unwrap_or_else(|| panic!("campaign star catalog is not initialized"))
    }

    pub fn retain_catalog(
        &self,
    ) -> std::rc::Rc<std::borrow::Cow<'static, [CStarDesc; CATALOG_LEN]>> {
        self.catalog
            .as_ref()
            .unwrap_or_else(|| panic!("campaign star catalog is not initialized"))
            .clone()
    }

    pub fn selected_star(&self) -> Option<&CStarDesc> {
        self.current_star.map(|id| &self.catalog()[id.0])
    }

    pub fn identify_star(&self, star: &CStarDesc) -> StarId {
        let base = self.catalog().as_ptr() as usize;
        let address = std::ptr::from_ref(star) as usize;
        let stride = std::mem::size_of::<CStarDesc>();
        let offset = address
            .checked_sub(base)
            .unwrap_or_else(|| panic!("current star precedes catalog"));
        assert!(
            offset.is_multiple_of(stride) && offset / stride < CATALOG_LEN,
            "current star outside catalog"
        );
        StarId(offset / stride)
    }

    pub fn select_star(&mut self, star: Option<&CStarDesc>) {
        self.current_star = star.map(|star| self.identify_star(star));
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Game {
    pub world: World,
    pub kernel: super::battle::record::Kernel,
}
impl Game {
    pub fn new() -> Self {
        Self {
            world: World::new(),
            kernel: super::battle::record::Kernel::new(),
        }
    }
}
impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryKey {
    start: usize,
    end: usize,
}
impl StoryKey {
    pub const fn new(start: usize, end: usize) -> Self {
        assert!(
            start <= end && end < story::NUM_GAME_STATE_BITS && end - start < 8,
            "invalid story byte key"
        );
        Self { start, end }
    }
    pub const fn start(self) -> usize {
        self.start
    }
    pub const fn end(self) -> usize {
        self.end
    }
}
pub const IN_HYPERSPACE: u32 = 3;
pub const NUM_SOLAR_SYSTEMS: usize = 502;
pub const NUM_HYPER_VORTICES: usize = 15;
pub const CATALOG_LEN: usize = NUM_SOLAR_SYSTEMS + 1 + (NUM_HYPER_VORTICES + 1) + 1;

/// `FUEL_TANK_SCALE` (`sis.h`): raw fuel points per displayed fuel unit.
pub const FUEL_TANK_SCALE: u32 = 100;

#[derive(Debug, Copy, Clone, Default)]
pub struct SisState {
    pub log_x: i32,
    pub log_y: i32,
    pub res_units: u32,
    pub fuel_on_board: u32,
    pub crew_enlisted: u16,
    pub total_element_mass: u16,
    pub total_bio_mass: u16,
    pub module_slots: [u8; 16usize],
    pub drive_slots: [u8; 11usize],
    pub jet_slots: [u8; 8usize],
    pub num_landers: u8,
    pub element_amounts: [u16; 8usize],
    pub ship_name: [u8; 16usize],
    pub commander_name: [u8; 16usize],
    pub planet_name: [u8; 16usize],
}

/// C: `STAR_DESC` (planets.h).
#[derive(Clone, Copy)]
pub struct CStarDesc {
    pub star_pt: crate::graphics::geometry::Point,
    pub star_type: u8,
    pub index: u8,
    pub prefix: u8,
    pub postfix: u8,
}

/// The flagship state as `SummPtr->SS = GlobData.flagship` copies it.
impl From<&SisState> for uqm_save::SisState {
    fn from(sis: &SisState) -> Self {
        Self {
            log_x: sis.log_x,
            log_y: sis.log_y,
            res_units: sis.res_units,
            fuel_on_board: sis.fuel_on_board,
            crew_enlisted: sis.crew_enlisted,
            total_element_mass: sis.total_element_mass,
            total_bio_mass: sis.total_bio_mass,
            module_slots: sis.module_slots,
            drive_slots: sis.drive_slots,
            jet_slots: sis.jet_slots,
            num_landers: sis.num_landers,
            element_amounts: sis.element_amounts,
            ship_name: sis.ship_name,
            commander_name: sis.commander_name,
            planet_name: sis.planet_name,
        }
    }
}

impl From<&uqm_save::SisState> for SisState {
    fn from(s: &uqm_save::SisState) -> Self {
        Self {
            log_x: s.log_x,
            log_y: s.log_y,
            res_units: s.res_units,
            fuel_on_board: s.fuel_on_board,
            crew_enlisted: s.crew_enlisted,
            total_element_mass: s.total_element_mass,
            total_bio_mass: s.total_bio_mass,
            module_slots: s.module_slots,
            drive_slots: s.drive_slots,
            jet_slots: s.jet_slots,
            num_landers: s.num_landers,
            element_amounts: s.element_amounts,
            ship_name: s.ship_name,
            commander_name: s.commander_name,
            planet_name: s.planet_name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_story_is_distinct_from_an_initialized_zero_value() {
        let mut world = World::new();
        assert_eq!(world.story_value(StoryKey::GLOBAL_FLAGS_AND_DATA), None);
        assert_eq!(world.story_state(StoryKey::GLOBAL_FLAGS_AND_DATA), 0);
        world.story = Some(StoryState::new());
        assert_eq!(world.story_value(StoryKey::GLOBAL_FLAGS_AND_DATA), Some(0));
        world.set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 3);
        assert_eq!(world.story_value(StoryKey::GLOBAL_FLAGS_AND_DATA), Some(3));
    }

    #[test]
    fn planet_names_keep_byte_truncation_termination_and_zero_padding() {
        let mut world = World::new();
        let text = std::ffi::CString::new([0xc3, 0xa1].repeat(9)).unwrap();
        world.set_planet_name(&text);
        assert_eq!(
            &world.data.flagship.planet_name[..15],
            &text.as_bytes()[..15]
        );
        assert_eq!(world.data.flagship.planet_name[15], 0);
        world.set_planet_name(c"Sol");
        assert_eq!(&world.data.flagship.planet_name[..4], b"Sol\0");
        assert_eq!(&world.data.flagship.planet_name[4..], &[0; 12]);
        world.set_planet_name(c"");
        assert_eq!(world.data.flagship.planet_name, [0; 16]);
    }

    #[test]
    fn calendar_date_is_a_detached_month_day_year_snapshot() {
        let mut world = World::new();
        world.clock.phase.month_index = 3;
        world.clock.phase.day_index = 6;
        world.clock.phase.year_index = 2156;
        let date = world.clock.date();
        world.clock.phase.day_index = 7;
        assert_eq!(date, (3, 6, 2156));
        assert_eq!(world.clock.date(), (3, 7, 2156));
    }

    #[test]
    fn campaign_pools_have_fixed_capacities_and_independent_fragment_storage() {
        let mut world = World::new();
        let first = world.built_ships().alloc().unwrap();
        world.built_ships().get_mut(first).crew_level = 7;
        world.built_ships().put(first);
        for _ in 1..12 {
            let id = world.built_ships().alloc().unwrap();
            world.built_ships().put(id);
        }
        assert!(world.built_ships().alloc().is_none());
        assert_eq!(world.npc_built_ships().count(), 0);
        assert!(!world.npc_built_ships().contains(first));
        let view = world.built_ships_ref();
        assert_eq!(view.count(), 12);
        assert_eq!(view.get(first).crew_level, 7);
        world.built_ships().reinit();
        assert!(!world.built_ships_ref().contains(first));
        assert_eq!(world.built_ships_ref().count(), 0);
    }

    #[test]
    fn fragment_views_mutate_only_the_selected_pool() {
        let mut world = World::new();
        let escort = world.built_ships().alloc().unwrap();
        let npc = world.npc_built_ships().alloc().unwrap();
        world.built_ships().get_mut(escort).crew_level = 42;
        assert_eq!(world.built_ships_ref().get(escort).crew_level, 42);
        assert_eq!(world.npc_built_ships_ref().get(npc).crew_level, 0);
        world.npc_built_ships().get_mut(npc).crew_level = 17;
        assert_eq!(world.npc_built_ships_ref().get(npc).crew_level, 17);
        assert_eq!(world.built_ships_ref().get(escort).crew_level, 42);
    }
}

#[cfg(test)]
mod default_tests {
    use super::*;

    #[test]
    fn encounter_selection_belongs_to_each_campaign_and_is_not_its_group_file() {
        let mut first = World::new();
        let mut second = World::new();
        assert_eq!(first.encounter_group, 0);
        first.last_encounter_group = 123;
        first.encounter_group = 7;
        second.encounter_group = 11;
        assert_eq!(
            (first.encounter_group, first.last_encounter_group),
            (7, 123)
        );
        assert_eq!(
            (second.encounter_group, second.last_encounter_group),
            (11, 0)
        );
        first.encounter_group = 0;
        assert_eq!(second.encounter_group, 11);
        assert_eq!(first.last_encounter_group, 123);
    }

    #[test]
    fn default_constructed_owner_has_initial_state() {
        let world = WorldData::default();
        assert_eq!(world.game.glob_flags, 0);
        assert!(world.game.module_cost.iter().all(|cost| *cost == 0));
        assert_eq!(World::new().clock.date(), (0, 0, 0));
    }
}
