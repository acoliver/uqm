//! Shared battle record layouts during the storage transition.
use crate::graphics::{drawable::FrameId, geometry::Point, intersection::IntersectControl};
pub use crate::math::velocity::VelocityDesc;
use crate::resource::ResourceKey;
use crate::strings::owned_table::EntryRef;
#[cfg(test)]
use crate::World as WorldOwner;

/// One element slot: the state races and modes edit through
/// `Cx::element_mut`, and the display, collision and ownership fields the
/// engine assigns through checked operations.
#[derive(Debug, Clone)]
pub struct ElementRecord {
    pub state: ElementState,
    pub intersect_control: IntersectControl,
    pub prim_index: u16,
    pub parent: crate::battle::Parent,
    pub target: Option<crate::battle::ElementId>,
    pub intersect_frame: crate::battle::frames::FrameSelection,
}

#[derive(Debug, Default)]
pub struct ShipRecord {
    pub species_id: u32,
    pub captains_name_index: u8,
    pub descriptor: Option<Box<RaceDescriptor>>,
    /// The combat state races and modes edit through `Cx::ship_state_mut`.
    pub state: ShipState,
    pub max_crew: u16,
    pub ship_cost: u8,
    pub index: u16,
    pub(in crate::battle) picker_resources: Option<crate::battle::link_queue::ShipPickerResources>,
    pub ship_element: Option<crate::battle::ElementId>,
}

#[derive(Debug, Copy, Clone)]
pub struct SoundSampleRecord {
    _unused: [u8; 0],
}

pub type MusicSampleRef = *mut *mut SoundSampleRecord;

#[derive(Debug, Clone)]
pub struct CaptainRecord {
    pub captain_rsc: ResourceKey,
    pub background: FrameId,
    pub turn: FrameId,
    pub thrust: FrameId,
    pub weapon: FrameId,
    pub special: crate::battle::frames::FrameSelection,
}

#[derive(Debug, Copy, Clone)]
pub struct IntelRecord {
    pub maneuverability_index: u16,
    pub weapon_range: u16,
}

#[derive(Debug, Copy, Clone)]
pub struct CharacteristicRecord {
    pub max_thrust: u16,
    pub thrust_increment: u16,
    pub energy_regeneration: u8,
    pub weapon_energy_cost: u8,
    pub special_energy_cost: u8,
    pub energy_wait: u8,
    pub turn_wait: u8,
    pub thrust_wait: u8,
    pub weapon_wait: u8,
    pub special_wait: u8,
    pub ship_mass: u8,
}

#[derive(Debug, Copy, Clone)]
pub struct ShipInfoRecord {
    pub ship_flags: u16,
    pub ship_cost: u8,
    pub crew_level: u16,
    pub max_crew: u16,
    pub energy_level: u8,
    pub max_energy: u8,
    pub race_strings_rsc: ResourceKey,
    pub icons_rsc: ResourceKey,
    pub melee_icon_rsc: ResourceKey,
    pub race_strings: Option<EntryRef>,
    pub icons: FrameId,
    pub melee_icon: FrameId,
}

#[derive(Debug, Copy, Clone)]
pub struct FleetRecord {
    pub strength: u16,
    pub known_loc: Point,
}

#[derive(Debug)]
pub struct DataRecord {
    pub ship_rsc: [ResourceKey; 3usize],
    pub weapon_rsc: [ResourceKey; 3usize],
    pub special_rsc: [ResourceKey; 3usize],
    pub captain_control: CaptainRecord,
    pub victory_ditty_rsc: ResourceKey,
    pub ship_sounds_rsc: ResourceKey,
    pub ship: crate::battle::frames::FrameArray,
    pub weapon: crate::battle::frames::FrameArray,
    pub special: crate::battle::frames::FrameArray,
    pub victory_ditty: MusicSampleRef,
    pub ship_sounds: Option<EntryRef>,
}

pub const MAX_DISPLAY_PRIMS: u32 = 330;

impl Default for ElementState {
    fn default() -> Self {
        let visual = Visual {
            location: Point { x: 0, y: 0 },
            image: Image {
                frame: FrameSelection::ABSENT,
                frames: crate::battle::frames::Frames::ABSENT,
            },
        };
        Self {
            player: 0,
            flags: 0,
            life: 0,
            hits: 0,
            mass: 0,
            turn: 0,
            thrust: 0,
            color_cycle: 0,
            velocity: VelocityDesc::new(),
            current: visual.clone(),
            next: visual,
            pre: None,
            post: None,
            collide: None,
            death: None,
        }
    }
}

impl Default for ElementRecord {
    fn default() -> Self {
        Self {
            state: ElementState::default(),
            intersect_control: IntersectControl {
                intersect_stamp: crate::graphics::intersection::Stamp {
                    origin: Point { x: 0, y: 0 },
                    frame: FrameId::NULL,
                },
                end_point: Point { x: 0, y: 0 },
                last_time_val: 0,
            },
            prim_index: 0,
            parent: Parent::None,
            target: None,
            intersect_frame: FrameSelection::ABSENT,
        }
    }
}

impl RaceStats {
    pub(super) fn decode(d: &RaceDescriptor) -> Self {
        let i = d.ship_info;
        Self {
            ship_info: Info {
                ship_flags: i.ship_flags,
                ship_cost: i.ship_cost,
                crew_level: i.crew_level,
                max_crew: i.max_crew,
                energy_level: i.energy_level,
                max_energy: i.max_energy,
            },
            characteristics: d.characteristics,
            intelligence: Intelligence {
                maneuverability: d.cyborg_control.maneuverability_index,
                weapon_range: d.cyborg_control.weapon_range,
            },
            state: d.race_state,
        }
    }
    pub(in crate::battle) fn apply(d: &mut RaceDescriptor, v: Self) {
        d.ship_info.ship_flags = v.ship_info.ship_flags;
        d.ship_info.ship_cost = v.ship_info.ship_cost;
        d.ship_info.crew_level = v.ship_info.crew_level;
        d.ship_info.max_crew = v.ship_info.max_crew;
        d.ship_info.energy_level = v.ship_info.energy_level;
        d.ship_info.max_energy = v.ship_info.max_energy;
        d.characteristics = v.characteristics;
        d.cyborg_control.maneuverability_index = v.intelligence.maneuverability;
        d.cyborg_control.weapon_range = v.intelligence.weapon_range;
        d.race_state = v.state;
    }
}

use crate::battle::views::*;
use crate::battle::{Cx, ElementId, Parent, ShipId};

impl Cx<'_> {
    pub fn ship(&self, id: ShipId) -> &ShipRecord {
        self.kernel.races[usize::from(id.side)].ship(id)
    }
    pub(super) fn ship_mut(&mut self, id: ShipId) -> &mut ShipRecord {
        self.kernel.races[usize::from(id.side)].ship_mut(id)
    }
    pub fn desc(&self, id: ShipId) -> &RaceDescriptor {
        self.ship(id)
            .descriptor
            .as_deref()
            .unwrap_or_else(|| panic!("ship {id:?} has no descriptor"))
    }
    pub(super) fn desc_mut(&mut self, id: ShipId) -> &mut RaceDescriptor {
        self.ship_mut(id)
            .descriptor
            .as_deref_mut()
            .unwrap_or_else(|| panic!("ship {id:?} has no descriptor"))
    }
    pub fn captain_controls(&self, id: ShipId) -> &CaptainRecord {
        &self.desc(id).ship_data.captain_control
    }
    pub(super) fn primitive(&mut self, id: ElementId) -> &mut crate::battle::DisplayPrimitive {
        let index = usize::from(self.kernel.elements[id].prim_index);
        assert!(index < 330, "invalid primitive index {index}");
        // SAFETY: the display authority remains live for the context's lifetime.
        self.kernel.display.get_mut(index as u16)
    }
}

impl Cx<'_> {
    pub fn element_mut(&mut self, id: ElementId) -> &mut ElementState {
        &mut self.kernel.elements.record_mut(id).state
    }
    pub fn ship_state_mut(&mut self, id: ShipId) -> &mut ShipState {
        &mut self.ship_mut(id).state
    }
}

impl Cx<'_> {
    pub fn race_stats_mut(&mut self, id: ShipId) -> Edit<'_, RaceStats, RaceDescriptor> {
        let value = self.race_stats(id);
        Edit {
            value,
            record: self.desc_mut(id),
            commit: RaceStats::apply,
        }
    }
}

#[derive(Debug)]
pub struct RaceDesc {
    pub(super) raw: Box<RaceDescriptor>,
}
impl RaceDesc {
    pub(super) fn empty() -> Self {
        Self::from_storage(Box::new(RaceDescriptor::EMPTY))
    }
    pub(super) fn from_storage(raw: Box<RaceDescriptor>) -> Self {
        Self { raw }
    }
    pub(super) fn into_storage(self) -> Box<RaceDescriptor> {
        self.raw
    }
    pub fn info(&self) -> &ShipInfoRecord {
        &self.raw.ship_info
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture_info_mut(&mut self) -> &mut ShipInfoRecord {
        &mut self.raw.ship_info
    }
    pub fn race(&self) -> Option<&'static crate::battle::Race> {
        self.raw.race
    }
    pub fn set_race(&mut self, race: &'static crate::battle::Race) {
        self.raw.race = Some(race);
    }
    pub fn callbacks(&self) -> [usize; 5] {
        self.raw.callbacks()
    }
    pub fn fleet(&self) -> &FleetRecord {
        &self.raw.fleet
    }
    pub fn address(&self) -> usize {
        std::ptr::from_ref(&*self.raw) as usize
    }
    pub fn cleanup(&mut self, world: &mut crate::battle::World) {
        self.raw.cleanup(world);
    }
    /// Extract the legacy record.
    pub fn into_legacy(self) -> RaceDescriptor {
        *self.raw
    }
}

impl RaceDescriptor {
    pub fn callbacks(&self) -> [usize; 5] {
        if let Some(race) = self.race {
            [
                race.uninit.map_or(0, |f| f as usize),
                self.race_callbacks
                    .pre
                    .resolve(race.preprocess)
                    .map_or(0, |f| f as usize),
                self.race_callbacks
                    .post
                    .resolve(race.postprocess)
                    .map_or(0, |f| f as usize),
                self.race_callbacks
                    .weapon
                    .resolve(race.init_weapon)
                    .map_or(0, |f| f as usize),
                race.intelligence.map_or(0, |f| f as usize),
            ]
        } else {
            [0; 5]
        }
    }
}

impl Subject {
    pub(super) fn decode(record: &ElementRecord) -> Self {
        Self {
            state: record.state.clone(),
            target: record.target,
            parent: record.parent,
            intersect: record.intersect_control,
            primitive: record.prim_index,
            intersect_frame: FrameSelection::retain(record.intersect_control.intersect_stamp.frame),
        }
    }
}

impl From<Subject> for ElementRecord {
    fn from(subject: Subject) -> Self {
        Self {
            state: subject.state,
            intersect_control: subject.intersect,
            prim_index: subject.primitive,
            parent: subject.parent,
            target: subject.target,
            intersect_frame: subject.intersect_frame,
        }
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    #[test]
    fn ship_ids_reject_reused_generations_and_keep_their_journal_key() {
        use crate::battle::link_queue::{LinkQueue, Starship};
        let mut battle = crate::battle::Battle::new();
        let mut kernel = crate::battle::record::Kernel::new();
        kernel.elements.reset_capacity(1);
        kernel.races[0].reset_capacity(1);
        let id = {
            let mut ships = LinkQueue::<Starship>::new(&mut kernel.races[0]);
            let link = ships.alloc().unwrap();
            ships.record_mut(link).state.crew = 7;
            ships.ship_id(link)
        };
        let mut world = WorldOwner::new();
        let cx = Cx::new(&mut battle, &mut world, &mut kernel);
        assert_eq!(cx.ship(id).state.crew, 7);
        let replacement = {
            let mut ships = LinkQueue::<Starship>::new(&mut cx.kernel.races[0]);
            let link = ships.link(id);
            ships.free(link);
            let next = ships.alloc().unwrap();
            ships.ship_id(next)
        };
        assert_ne!(replacement.generation(), id.generation());
        assert_eq!(replacement.slot_key(), id.slot_key());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cx.ship(id))).is_err());
        assert_eq!(cx.ship(replacement).state.crew, 0);
    }
    #[test]
    fn ip_group_parent_keeps_identity_across_slot_reuse() {
        let mut world = WorldOwner::new();
        let original = world.ip_groups().alloc().unwrap();
        let parent = Parent::IpGroup(original);
        world.ip_groups().free(original);
        let replacement = world.ip_groups().alloc().unwrap();
        assert_eq!(world.ip_groups_ref().slot(replacement), 0);
        assert_ne!(
            Parent::IpGroup(replacement),
            parent,
            "a reused slot has a new parent identity"
        );
    }

    #[test]
    #[serial_test::serial]
    fn pointer_free_values_roundtrip_record_scalars_and_subject_metadata() {
        let mut raw = ElementRecord {
            prim_index: 17,
            ..ElementRecord::default()
        };
        raw.state.flags = 513;
        raw.state.player = 1;
        raw.state.color_cycle = 9;
        raw.state.set_life_span(21);
        raw.state.set_hit_points(7);
        raw.state.set_mass_points(5);
        raw.state.set_turn_wait(12);
        raw.state.set_thrust_wait(13);
        raw.state.current.location = Point { x: 11, y: 12 };
        raw.state.next.location = Point { x: 21, y: 22 };
        raw.intersect_control.last_time_val = 31;
        let mut subject = Subject::decode(&raw);
        assert_eq!(subject.life_span(), 21);
        assert_eq!(subject.hit_points(), 7);
        assert_eq!(subject.mass_points(), 5);
        assert_eq!(subject.turn_wait(), 12);
        assert_eq!(subject.thrust_wait(), 13);
        subject.set_life_span(44);
        subject.set_hit_points(8);
        subject.set_mass_points(6);
        subject.set_turn_wait(14);
        subject.set_thrust_wait(15);
        let mut world = WorldOwner::new();
        let group = world.ip_groups().alloc().unwrap();
        subject.parent = Parent::IpGroup(group);
        let encoded = ElementRecord::from(subject);
        assert_eq!(Subject::decode(&encoded).parent, Parent::IpGroup(group));
        assert_eq!(encoded.prim_index, 17);
        assert_eq!(encoded.intersect_control.last_time_val, 31);
        assert_eq!(encoded.state.current.location.x, 11);
        assert_eq!(encoded.state.next.location.y, 22);
        assert_eq!(encoded.state.flags, 513);
        assert_eq!(encoded.state.player, 1);
        assert_eq!(encoded.state.color_cycle, 9);
        assert_eq!(
            (
                encoded.state.life_span(),
                encoded.state.hit_points(),
                encoded.state.mass_points(),
                encoded.state.turn_wait(),
                encoded.state.thrust_wait()
            ),
            (44, 8, 6, 14, 15)
        );
    }
    #[test]
    fn element_and_ship_edits_write_the_record_in_place() {
        let mut battle = crate::battle::Battle::new();
        let mut kernel = Kernel::new();
        kernel.elements.reset_capacity(1);
        kernel.races[0].reset_capacity(1);
        let element = kernel.elements.alloc().unwrap();
        kernel.elements.record_mut(element).prim_index = 5;
        let ship = {
            let mut ships = crate::battle::link_queue::LinkQueue::<
                crate::battle::link_queue::Starship,
            >::new(&mut kernel.races[0]);
            let link = ships.alloc().unwrap();
            ships.record_mut(link).species_id = 3;
            ships.ship_id(link)
        };
        let mut world = WorldOwner::new();
        let mut cx = Cx::new(&mut battle, &mut world, &mut kernel);
        let state = cx.element_mut(element);
        state.life = 55;
        state.hits = 2;
        cx.ship_state_mut(ship).facing = 7;
        cx.ship_state_mut(ship).energy_counter = 9;
        assert_eq!(
            (cx.element(element).life, cx.element(element).hits),
            (55, 2)
        );
        assert_eq!(cx.elements()[element].prim_index, 5);
        assert_eq!(cx.ship_state(ship).facing, 7);
        assert_eq!(cx.ship(ship).state.energy_counter, 9);
        assert_eq!(cx.ship(ship).species_id, 3);
    }
    #[test]
    fn descriptor_values_preserve_resources_while_updating_stats() {
        let mut descriptor = RaceDescriptor::EMPTY;
        descriptor.ship_data.ship_rsc[0] = Some(c"retained");
        let mut stats = RaceStats::decode(&descriptor);
        stats.ship_info.energy_level = 10;
        stats.intelligence.weapon_range = 231;
        RaceStats::apply(&mut descriptor, stats);
        assert_eq!(descriptor.ship_info.energy_level, 10);
        assert_eq!(descriptor.cyborg_control.weapon_range, 231);
        assert_eq!(descriptor.ship_data.ship_rsc[0], Some(c"retained"));
        let value = RaceDesc::from_storage(Box::new(descriptor));
        let raw = value.into_legacy();
        assert_eq!(raw.ship_info.energy_level, 10);
    }
}

impl RaceDescriptor {
    pub fn cleanup(&mut self, world: &mut crate::battle::World) {
        if let Some(uninit) = self.race.and_then(|race| race.uninit) {
            let mut stats = RaceStats::decode(self);
            uninit(world, &mut stats);
            RaceStats::apply(self, stats);
        }
    }
}

#[repr(align(16))]
#[derive(Debug)]
pub struct RaceDescriptor {
    pub assets: Option<Box<super::ship_assets::ShipAssets>>,
    pub loaded_victory: Option<crate::sound::resource_types::LoadedMusic>,
    pub loaded_sounds: Option<crate::sound::owned_bank::LoadedSoundBank>,
    pub resources: super::template::RaceResources,
    pub ship_info: ShipInfoRecord,
    pub fleet: FleetRecord,
    pub __bindgen_padding_0: [u16; 5usize],
    pub characteristics: CharacteristicRecord,
    pub ship_data: DataRecord,
    pub cyborg_control: IntelRecord,
    pub race: Option<&'static crate::battle::race::Race>,
    pub race_state: crate::battle::race::RaceState,
    pub race_callbacks: crate::battle::race::Callbacks,
}

pub use crate::kernel::Kernel;

#[cfg(test)]
mod kernel_tests {
    use super::*;
    #[test]
    fn loading_during_a_callback_retains_its_ship_through_battle_cleanup() {
        let mut kernel = Kernel::new();
        kernel.races[0].reset_capacity(1);
        let ship = kernel.races[0].pool.alloc(ShipRecord::default()).unwrap();
        kernel.races[0].pool.get_mut(ship).state.special_counter = 7;
        kernel.races[0].pool.put(ship);
        kernel.begin_battle();
        kernel.request_ship_reset();
        assert!(kernel.races[0].pool.head().is_none());
        assert_eq!(kernel.races[0].pool.get(ship).state.special_counter, 7);
        kernel.races[0].pool.get_mut(ship).state.special_counter = 10;
        kernel.finish_battle();
        assert_eq!(kernel.races[0].pool.get(ship).state.special_counter, 10);
        kernel.complete_ship_reset();
        assert!(!kernel.races[0].pool.contains(ship));
        let replacement = kernel.races[0].pool.alloc(ShipRecord::default()).unwrap();
        assert_eq!(replacement.index(), ship.index());
        assert_ne!(replacement.generation(), ship.generation());
        assert_eq!(
            kernel.races[0].pool.get(replacement).state.special_counter,
            0
        );
    }
    #[test]
    fn separate_lifecycles_reset_state_and_keep_parallax_backing_stable_when_moved() {
        let mut kernel = Kernel::new();
        let address = kernel.star_planes[0].points.as_ptr();
        kernel.instant_victory = 1;
        kernel.status_offsets = [7, 11];
        let moved = Box::new(kernel);
        assert_eq!(moved.star_planes[0].points.as_ptr(), address);
        assert_eq!(
            moved.star_planes.each_ref().map(|p| p.points.len()),
            [30, 60, 90]
        );
        assert_eq!(moved.status_offsets, [7, 11]);
        let fresh = Kernel::new();
        assert_eq!(fresh.instant_victory, 0);
        assert!(fresh.battle_music.is_none());
        assert_eq!(fresh.ditty_playing, 0);
        assert_eq!(fresh.space_origin.x, 0);
        assert_eq!(fresh.space_origin.y, 0);
        assert_eq!(fresh.status_offsets, [0; 2]);
        assert!(fresh.player_input.iter().all(Option::is_none));
        assert!(fresh.game_sounds.is_none());
        assert!(fresh.winner.is_none());
        assert_eq!(fresh.sounds.count, 0);
        assert_eq!(fresh.channels.borrow().lru, [0, 1, 2, 3]);
    }
}

impl RaceDesc {
    pub fn recover_crew(&mut self, crew: u16) -> u16 {
        let info = &mut self.raw.ship_info;
        recover_ship_crew(&mut info.crew_level, info.max_crew, crew)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl RaceDesc {
    pub fn fixture(raw: Box<RaceDescriptor>) -> Self {
        Self::from_storage(raw)
    }
}

pub fn recover_ship_crew(remaining: &mut u16, maximum: u16, crew: u16) -> u16 {
    let mut value = *remaining;
    if value != 0 {
        value = if i32::from(crew) >= i32::from(maximum) - i32::from(value) {
            maximum
        } else {
            value.wrapping_add(crew)
        };
    }
    *remaining = value;
    value
}

impl Kernel {
    pub fn reset_race_capacities(&mut self, capacity: usize) {
        for pool in &mut self.races {
            pool.reset_capacity(capacity);
        }
    }
}

impl Kernel {
    pub fn shared_frame_source(
        &self,
        role: super::views::SharedFrames,
    ) -> &[crate::graphics::drawable::FrameId; 3] {
        match role {
            super::views::SharedFrames::Asteroid => &self.asteroid,
            super::views::SharedFrames::Explosion => &self.explosion,
            _ => panic!("not a battle shared frame role {role:?}"),
        }
    }
}

impl Kernel {
    pub fn element_sound_source(&self, token: usize) -> Option<crate::battle::ElementId> {
        self.elements.sound_source(token)
    }
}
