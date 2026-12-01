//! The melee catalog: one loaded descriptor per melee species, kept in
//! loaded-name byte order. Equal names keep their admission order.
use uqm_engine::battle::frames::FrameSelection;
use uqm_engine::battle::kernel::{CatalogEntry, MasterCatalog};
use uqm_engine::battle::record::{FleetRecord, ShipInfoRecord};
use uqm_engine::battle::RaceDesc;
use uqm_engine::collections::pool::Id;
use uqm_engine::species::Species;
use uqm_engine::{Kernel, World};

/// A position in the catalog's loaded-name order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CatalogIndex(u16);

impl CatalogIndex {
    pub const fn new(index: u16) -> Self {
        Self(index)
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Picker values retained independently of the catalog descriptors.
#[derive(Clone, Debug)]
pub struct ShipChoice {
    pub cost: u16,
    pub icon: FrameSelection,
    pub melee_icon: FrameSelection,
}

/// Value copy of one catalog entry.
#[derive(Clone, Copy)]
pub struct MasterShip {
    pub species: Species,
    pub info: ShipInfoRecord,
    pub fleet: FleetRecord,
}

fn entries(queue: &MasterCatalog) -> impl Iterator<Item = Id<CatalogEntry>> + '_ {
    std::iter::successors(queue.head(), move |&id| queue.succ(id))
}

fn entry_at(queue: &MasterCatalog, index: CatalogIndex) -> Option<&CatalogEntry> {
    entries(queue)
        .nth(usize::from(index.get()))
        .map(|id| queue.get(id))
}

fn entry_of(queue: &MasterCatalog, species: Species) -> Option<&CatalogEntry> {
    entries(queue)
        .map(|id| queue.get(id))
        .find(|entry| entry.species == species)
}

fn master(entry: &CatalogEntry) -> MasterShip {
    MasterShip {
        species: entry.species,
        info: *entry.descriptor.info(),
        fleet: *entry.descriptor.fleet(),
    }
}

/// Why a species could not join the melee catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogError {
    /// The descriptor or one of its required assets did not load.
    Unavailable(Species),
    /// The descriptor loaded without a ship name to order it by.
    Unnamed(Species),
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(species) => write!(f, "species {species:?} did not load"),
            Self::Unnamed(species) => write!(f, "species {species:?} has no loaded ship name"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// Load `species`' catalog descriptor and insert it after every entry whose
/// loaded name is not greater. The first melee species starts a new catalog.
/// A descriptor without a loaded name is released before the error returns.
pub fn load_entry(
    world: &mut World,
    kernel: &mut Kernel,
    species: Species,
) -> Result<(), CatalogError> {
    if species == Species::Arilou {
        assert_eq!(kernel.master_queue.count(), 0, "catalog already loaded");
    }
    let descriptor = crate::ships::load_descriptor(
        &kernel.renderer,
        &kernel.content(),
        kernel.trace(),
        world,
        species,
        false,
    )
    .ok_or(CatalogError::Unavailable(species))?;
    let Some(name) = descriptor.catalog_name().map(<[u8]>::to_vec) else {
        descriptor.unload(world, kernel.trace(), false);
        return Err(CatalogError::Unnamed(species));
    };
    let id = kernel
        .master_queue
        .alloc(CatalogEntry {
            species,
            descriptor,
        })
        .unwrap_or_else(|| panic!("master catalog capacity"));
    let before = {
        let queue = &kernel.master_queue;
        entries(queue)
            .find(|&other| Some(name.as_slice()) < queue.get(other).descriptor.catalog_name())
    };
    kernel.master_queue.insert_before(id, before);
    Ok(())
}

/// Release every catalog descriptor in catalog order.
pub fn free(world: &mut World, kernel: &mut Kernel) {
    let trace = kernel.trace().clone();
    let queue = &mut kernel.master_queue;
    while let Some(id) = queue.head() {
        queue.remove(id);
        queue.free(id).descriptor.unload(world, &trace, false);
    }
    queue.reinit();
}

pub fn choices(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    queue: &MasterCatalog,
) -> Vec<ShipChoice> {
    entries(queue)
        .map(|id| {
            let info = queue.get(id).descriptor.info();
            ShipChoice {
                cost: u16::from(info.ship_cost),
                icon: FrameSelection::retain(renderer, info.icons),
                melee_icon: FrameSelection::retain(renderer, info.melee_icon),
            }
        })
        .collect()
}

pub fn choice_cost(catalog: &[ShipChoice], index: CatalogIndex) -> u16 {
    catalog
        .get(usize::from(index.get()))
        .map_or(0, |ship| ship.cost)
}

pub fn find(queue: &MasterCatalog, species: Species) -> Option<CatalogIndex> {
    entries(queue)
        .position(|id| queue.get(id).species == species)
        .map(|position| CatalogIndex(position as u16))
}

pub fn descriptor_in(kernel: &Kernel, index: CatalogIndex) -> Option<&RaceDesc> {
    entry_at(&kernel.master_queue, index).map(|entry| &entry.descriptor)
}

pub fn master_in(kernel: &Kernel, index: CatalogIndex) -> Option<MasterShip> {
    entry_at(&kernel.master_queue, index).map(master)
}

pub fn snapshot(kernel: &Kernel) -> Vec<MasterShip> {
    let queue = &kernel.master_queue;
    entries(queue).map(|id| master(queue.get(id))).collect()
}

pub fn find_master_ship(kernel: &Kernel, species: Species) -> Option<MasterShip> {
    entry_of(&kernel.master_queue, species).map(master)
}

pub fn picker_resources(
    kernel: &Kernel,
    species: Species,
) -> uqm_engine::battle::link_queue::ShipPickerResources {
    entry_of(&kernel.master_queue, species)
        .unwrap_or_else(|| panic!("master species {species:?}"))
        .descriptor
        .picker_resources()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::battle::record::RaceDescriptor;

    fn push(queue: &mut MasterCatalog, species: Species, cost: u8) {
        let mut descriptor = RaceDescriptor::EMPTY;
        descriptor.stats.ship_info.ship_cost = cost;
        let id = queue
            .alloc(CatalogEntry {
                species,
                descriptor: RaceDesc::fixture(Box::new(descriptor)),
            })
            .unwrap();
        queue.put(id);
    }

    #[test]
    fn cost_uses_the_owned_catalog_in_queue_order() {
        let mut kernel = Kernel::new();
        let ships = &mut kernel.master_queue;
        let first = CatalogIndex::new(0);
        assert_eq!(choice_cost(&choices(&kernel.renderer, ships), first), 0);
        push(ships, Species::Syreen, 23);
        push(ships, Species::Arilou, 16);
        assert_eq!(choice_cost(&choices(&kernel.renderer, ships), first), 23);
        assert_eq!(
            choice_cost(&choices(&kernel.renderer, ships), CatalogIndex::new(1)),
            16
        );
        assert_eq!(
            choice_cost(&choices(&kernel.renderer, ships), CatalogIndex::new(2)),
            0
        );
        assert_eq!(
            choice_cost(
                &choices(&kernel.renderer, ships),
                CatalogIndex::new(u16::MAX)
            ),
            0
        );
        let retained = choices(&kernel.renderer, ships);
        assert!(retained[0].icon.is_absent());
        assert!(retained[0].melee_icon.is_absent());
        let id = ships.head().unwrap();
        ships.remove(id);
        let retired = ships.free(id);
        assert_eq!(retired.species, Species::Syreen);
        assert_eq!(retired.descriptor.info().ship_cost, 23);
        assert_eq!(choice_cost(&choices(&kernel.renderer, ships), first), 16);
    }

    #[test]
    fn catalog_errors_name_the_species_and_the_cause() {
        assert_eq!(
            CatalogError::Unavailable(Species::Orz).to_string(),
            "species Orz did not load"
        );
        assert_eq!(
            CatalogError::Unnamed(Species::SisShip).to_string(),
            "species SisShip has no loaded ship name"
        );
    }

    #[test]
    fn lookup_uses_queue_order_and_reports_absent_species() {
        let mut kernel = Kernel::new();
        assert_eq!(find(&kernel.master_queue, Species::Arilou), None);
        for species in [Species::Syreen, Species::Arilou, Species::Chmmr] {
            push(&mut kernel.master_queue, species, 0);
        }
        let ships = &kernel.master_queue;
        assert_eq!(find(ships, Species::Arilou), Some(CatalogIndex::new(1)));
        assert_eq!(find(ships, Species::Chmmr), Some(CatalogIndex::new(2)));
        assert_eq!(find(ships, Species::Orz), None);
        assert_eq!(
            master_in(&kernel, CatalogIndex::new(2)).map(|ship| ship.species),
            Some(Species::Chmmr)
        );
        assert!(master_in(&kernel, CatalogIndex::new(3)).is_none());
        assert!(descriptor_in(&kernel, CatalogIndex::new(3)).is_none());
        assert_eq!(
            find_master_ship(&kernel, Species::Syreen).map(|ship| ship.species),
            Some(Species::Syreen)
        );
        assert!(find_master_ship(&kernel, Species::Orz).is_none());
        assert_eq!(
            snapshot(&kernel)
                .iter()
                .map(|ship| ship.species)
                .collect::<Vec<_>>(),
            [Species::Syreen, Species::Arilou, Species::Chmmr]
        );
        let ships = &mut kernel.master_queue;
        ships.reinit();
        assert_eq!(find(ships, Species::Arilou), None);
        for &species in Species::melee() {
            push(ships, species, 0);
        }
        assert!(ships
            .alloc(CatalogEntry {
                species: Species::SisShip,
                descriptor: RaceDesc::fixture(Box::new(RaceDescriptor::EMPTY)),
            })
            .is_none());
    }
}
