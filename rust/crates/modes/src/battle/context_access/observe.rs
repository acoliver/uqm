//! Immutable observations of typed element and ship links for automation.
use uqm_engine::battle::access::observe::ElementObservation;
use uqm_engine::battle::{
    link_queue::{LinkView, Starship},
    record::*,
    views::*,
};

use uqm_engine::collections::observation::SlotKey;

pub fn elements(
    elements: &uqm_engine::battle::ElementTable,
    parent: impl Fn(uqm_engine::battle::ElementId) -> Option<SlotKey>,
) -> Vec<ElementObservation> {
    elements
        .ids()
        .map(|id| uqm_engine::battle::access::observe::element(elements, id, parent(id)))
        .collect()
}

pub struct ShipObservation<'a> {
    pub state: ShipState,
    pub pick: uqm_engine::battle::link_queue::PickShip,
    pub identity: SlotKey,
    pub pred: Option<SlotKey>,
    pub succ: Option<SlotKey>,
    pub element: Option<SlotKey>,
    #[cfg(test)]
    lifetime: std::marker::PhantomData<&'a ()>,
    pub icons: uqm_engine::graphics::drawable::FrameId,
    pub strings: Option<uqm_engine::strings::owned_table::EntryRef>,
    pub race: Option<DescriptorObservation<'a>>,
}
pub struct DescriptorObservation<'a> {
    pub address: usize,
    pub info: &'a ShipInfoRecord,
    pub resources: &'a uqm_engine::battle::RaceResources,
    pub data: &'a DataRecord,
    pub fleet: &'a FleetRecord,
    pub characteristics: &'a CharacteristicRecord,
    pub intel: &'a Intelligence,
    pub callbacks: [&'static str; 5],
    pub code_loaded: bool,
    pub custom: CustomData<'a>,
}
pub enum CustomData<'a> {
    None,
    Androsynth(Option<uqm_engine::battle::CollisionHook>),
    NativePkunk {
        phoenix: Option<SlotKey>,
        saved: [Option<uqm_engine::battle::ElementHook>; 3],
    },
    NativeUmgah(u16),
    Mmrnmhrm(&'a CharacteristicRecord),
    Sis(&'a uqm_engine::battle::race::SisState),
}
impl<'a> CustomData<'a> {
    fn decode(state: &'a uqm_engine::battle::RaceState) -> Self {
        use uqm_engine::battle::RaceState;
        match state {
            RaceState::Androsynth { collision } => return Self::Androsynth(*collision),
            RaceState::Mmrnmhrm { alternate } => return Self::Mmrnmhrm(alternate),
            RaceState::Pkunk {
                phoenix,
                saved_pre,
                saved_post,
                saved_death,
            } => {
                return Self::NativePkunk {
                    phoenix: phoenix.map(uqm_engine::battle::ElementId::slot_key),
                    saved: [*saved_pre, *saved_post, *saved_death],
                };
            }
            RaceState::Sis(data) => return Self::Sis(data),
            RaceState::Umgah { previous_facing } => {
                return previous_facing.map_or(Self::None, Self::NativeUmgah)
            }
            _ => {}
        }
        Self::None
    }
}
pub fn ships(queue: &uqm_engine::battle::link_queue::RacePool) -> Vec<ShipObservation<'_>> {
    let ships = LinkView::<Starship>::borrow(queue);
    let mut result = Vec::new();
    let mut next = ships.head();
    while let Some(id) = next {
        let s = uqm_engine::battle::access::observe::ship_record(queue, id);
        next = ships.succ(id);
        let (race, icons, strings) = {
            let resources = uqm_engine::battle::access::observe::ship_resources(queue, id);
            let race = resources.descriptor.map(|d| DescriptorObservation {
                address: d.address,
                info: d.info,
                resources: d.resources,
                data: d.data,
                fleet: d.fleet,
                characteristics: d.characteristics,
                intel: d.intel,
                callbacks: d.callbacks,
                code_loaded: d.code_loaded,
                custom: CustomData::decode(d.state),
            });
            (race, resources.icons, resources.strings)
        };
        result.push(ShipObservation {
            state: s.state,
            pick: s.pick,
            identity: s.identity,
            pred: s.pred,
            succ: s.succ,
            element: s.element,
            icons,
            strings,
            race,
            #[cfg(test)]
            lifetime: std::marker::PhantomData,
        });
    }
    result
}
