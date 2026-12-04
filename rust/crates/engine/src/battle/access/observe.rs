//! Checked record and resource field projections for immutable observers.
use super::super::ElementId;
use super::super::ElementTable;
use super::super::{
    link_queue::{LinkId, LinkView, Starship},
    record::*,
    views::*,
};
use crate::collections::observation::SlotKey;
impl super::super::Cx<'_> {
    /// The journal key of the ship or group that owns an element.
    pub fn element_parent_key(&self, id: ElementId) -> Option<SlotKey> {
        use super::super::Parent;
        match self.kernel.elements[id].parent {
            Parent::None => None,
            Parent::Ship(ship) => Some(ship.slot_key()),
            Parent::IpGroup(group) => Some(group.slot_key()),
        }
    }
}

/// A linked element with its neighbours, parent and target named by journal key.
#[derive(Clone)]
pub struct ElementObservation {
    pub state: ElementState,
    pub identity: SlotKey,
    pub pred: Option<SlotKey>,
    pub succ: Option<SlotKey>,
    pub parent: Option<SlotKey>,
    pub target: Option<SlotKey>,
    pub primitive: u16,
    pub intersect: crate::graphics::intersection::IntersectControl,
}
impl std::ops::Deref for ElementObservation {
    type Target = ElementState;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

pub fn element(table: &ElementTable, id: ElementId, parent: Option<SlotKey>) -> ElementObservation {
    let record = &table[id];
    let target = record.target.map(|target| {
        assert!(table.contains(target), "stale element target {target:?}");
        target.slot_key()
    });
    ElementObservation {
        state: record.state.clone(),
        identity: id.slot_key(),
        pred: table.pred(id).map(ElementId::slot_key),
        succ: table.succ(id).map(ElementId::slot_key),
        parent,
        target,
        primitive: record.prim_index,
        intersect: record.intersect_control,
    }
}
pub struct ShipRecordObservation {
    pub state: ShipState,
    pub pick: super::super::link_queue::PickShip,
    pub identity: SlotKey,
    pub pred: Option<SlotKey>,
    pub succ: Option<SlotKey>,
    pub element: Option<SlotKey>,
}

pub fn ship_record(
    pool: &super::super::link_queue::RacePool,
    id: LinkId<Starship>,
) -> ShipRecordObservation {
    let ships = LinkView::<Starship>::borrow(pool);
    let s = ships.record(id);
    ShipRecordObservation {
        state: s.state,
        pick: ships.get(id),
        identity: id.slot_key(),
        pred: ships.pred(id).map(LinkId::slot_key),
        succ: ships.succ(id).map(LinkId::slot_key),
        element: s.ship_element.map(ElementId::slot_key),
    }
}

pub struct ShipResourceObservation<'a> {
    pub descriptor: Option<DescriptorRecordObservation<'a>>,
    pub icons: crate::graphics::drawable::FrameId,
    pub strings: Option<crate::strings::owned_table::EntryRef>,
}
pub struct DescriptorRecordObservation<'a> {
    pub address: usize,
    pub info: &'a ShipInfoRecord,
    pub resources: &'a crate::battle::template::RaceResources,
    pub data: &'a DataRecord,
    pub fleet: &'a FleetRecord,
    pub characteristics: &'a CharacteristicRecord,
    pub intel: &'a crate::battle::views::Intelligence,
    pub callbacks: [&'static str; 5],
    pub code_loaded: bool,
    pub state: &'a super::super::RaceState,
}
/// The descriptor and picker resources the queue entry owns, borrowed with the pool.
pub fn ship_resources(
    pool: &super::super::link_queue::RacePool,
    id: LinkId<Starship>,
) -> ShipResourceObservation<'_> {
    let s = LinkView::<Starship>::borrow(pool).into_record(id);
    let icons = s
        .picker_resources
        .as_ref()
        .map_or(crate::graphics::drawable::FrameId::NULL, |resources| {
            resources.icon().raw()
        });
    ShipResourceObservation {
        descriptor: s
            .descriptor
            .as_deref()
            .map(|d| DescriptorRecordObservation {
                address: d as *const _ as usize,
                info: &d.stats.ship_info,
                resources: &d.resources,
                data: &d.ship_data,
                fleet: &d.fleet,
                characteristics: &d.stats.characteristics,
                intel: &d.stats.intelligence,
                callbacks: d.callbacks(),
                code_loaded: d.race.is_some(),
                state: &d.stats.state,
            }),
        icons,
        strings: s
            .picker_resources
            .as_ref()
            .and_then(|resources| resources.strings.as_ref())
            .map(crate::strings::owned_table::TextEntry::entry_ref),
    }
}

#[cfg(test)]
mod owner_tests {
    use super::super::super::{Battle, Cx, Parent};

    #[test]
    fn scalar_ship_observation_does_not_follow_resource_handles() {
        let mut game = crate::Game::new();
        game.kernel.reset_ship_capacity(0, 1);
        let mut ships = game.kernel.ships(0);
        let link = ships.alloc().unwrap();
        let record = ships.record_mut(link);
        record.state.facing = 9;
        record.state.crew = 42;
        let mut descriptor = crate::battle::record::RaceDescriptor::EMPTY;
        descriptor.stats.ship_info.icons =
            crate::graphics::drawable::FrameId::fixture(0x1234 << 16);
        descriptor.stats.ship_info.race_strings =
            Some(crate::strings::owned_table::EntryRef::new(0x5678, 0));
        record.descriptor = Some(Box::new(descriptor));
        ships.put(link);
        let observed = super::ship_record(&game.kernel.races[0], link);
        assert_eq!(observed.state.facing, 9);
        assert_eq!(observed.state.crew, 42);
        assert_eq!(observed.pick.crew, 42);
        assert_eq!(observed.identity, link.slot_key());
        assert_eq!(observed.pred, None);
        assert_eq!(observed.succ, None);
        assert_eq!(observed.element, None);
    }

    #[test]
    fn callback_parent_identity_uses_the_retained_kernel_without_publication() {
        let mut game = crate::Game::new();
        game.kernel.reset_ship_capacity(1, 1);
        let mut ships = game.kernel.ships(1);
        let link = ships.alloc().unwrap();
        let ship = ships.ship_id(link);
        let element = game.kernel.elements.alloc().unwrap();
        game.kernel.elements.record_mut(element).parent = Parent::Ship(ship);
        let mut battle = Battle::new();
        let cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        assert_eq!(cx.element_parent_key(element), Some(ship.slot_key()));
        let observed = super::element(cx.elements(), element, cx.element_parent_key(element));
        assert_eq!(observed.parent, Some(ship.slot_key()));
        assert_eq!(observed.identity, element.slot_key());
    }
}
