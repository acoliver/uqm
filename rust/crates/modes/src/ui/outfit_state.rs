//! Owned flagship transactions for the module-installation menu.
use crate::starbase::module_guard;
use crate::starbase::sis_modules as equipment;
use crate::starbase::sis_modules::ModuleType;

use uqm_engine::World;

pub(super) const EMPTY_SLOT: u8 = equipment::NUM_MODULES as u8;

fn price(world: &World, piece: ModuleType) -> u32 {
    module_guard::module_price(&world.data.game.module_cost.into(), piece)
}

pub(super) fn can_install(world: &World, slot: usize, new_piece: u8) -> bool {
    use module_guard::{ModuleCheck, ShipLoad};
    let sis = &world.data.flagship;
    if let Some(piece) = ModuleType::from_u8(new_piece) {
        return module_guard::check_module_purchase(sis.res_units, price(world, piece))
            == ModuleCheck::Allowed;
    }
    if new_piece != equipment::EMPTY_MODULE_SLOT {
        return true;
    }
    let slots = equipment::ModuleSlots::from_flagship(&sis.module_slots);
    module_guard::check_module_removal(
        &slots,
        slot,
        ShipLoad {
            crew_enlisted: sis.crew_enlisted,
            fuel_on_board: sis.fuel_on_board,
            total_element_mass: sis.total_element_mass,
        },
    ) == Ok(ModuleCheck::Allowed)
}

pub(super) fn apply_piece(world: &mut World, slot: i16, new_piece: u8, old_piece: u8) -> i32 {
    use crate::starbase::module_chooser::SlotKind;
    let piece = ModuleType::from_u8(new_piece)
        .or_else(|| ModuleType::from_u8(old_piece))
        .unwrap_or_else(|| panic!("outfit transaction must purchase or sell a piece"));
    let buying = new_piece < EMPTY_SLOT;
    let cost = price(world, piece) as i32;
    let sis = &mut world.data.flagship;
    match SlotKind::holding(piece) {
        SlotKind::Lander if buying => sis.num_landers += 1,
        SlotKind::Lander => sis.num_landers -= 1,
        SlotKind::Drive => sis.drive_slots[slot as usize] = new_piece,
        SlotKind::Jet => sis.jet_slots[slot as usize] = new_piece,
        SlotKind::Module => sis.module_slots[slot as usize] = new_piece,
    }
    if buying {
        -cost
    } else {
        cost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.data.flagship.module_slots.fill(EMPTY_SLOT + 2);
        world
    }

    #[test]
    fn purchase_requires_the_exact_scaled_price() {
        let mut world = world();
        world.data.game.module_cost[ModuleType::CrewPod as usize] = 3;
        world.data.flagship.res_units = 3 * module_guard::MODULE_COST_SCALE - 1;
        assert!(!can_install(&world, 0, ModuleType::CrewPod as u8));
        world.data.flagship.res_units += 1;
        assert!(can_install(&world, 0, ModuleType::CrewPod as u8));
    }

    #[test]
    fn removal_keeps_crew_fuel_and_cargo_within_remaining_capacity() {
        let mut world = world();
        let sis = &mut world.data.flagship;
        sis.module_slots[0] = ModuleType::CrewPod as u8;
        sis.crew_enlisted = 1;
        assert!(!can_install(&world, 0, EMPTY_SLOT + 2));
        world.data.flagship.crew_enlisted = 0;
        assert!(can_install(&world, 0, EMPTY_SLOT + 2));
        world.data.flagship.module_slots[1] = ModuleType::HighEffFuelSys as u8;
        world.data.flagship.fuel_on_board = equipment::FUEL_RESERVE + 1;
        assert!(!can_install(&world, 1, EMPTY_SLOT + 2));
        world.data.flagship.fuel_on_board -= 1;
        assert!(can_install(&world, 1, EMPTY_SLOT + 2));
        world.data.flagship.module_slots[2] = ModuleType::StorageBay as u8;
        world.data.flagship.total_element_mass = 1;
        assert!(!can_install(&world, 2, EMPTY_SLOT + 2));
        world.data.flagship.total_element_mass = 0;
        assert!(can_install(&world, 2, EMPTY_SLOT + 2));
    }

    #[test]
    fn installation_updates_only_the_selected_slot_and_returns_the_gauge_delta() {
        let mut world = world();
        world.data.game.module_cost[ModuleType::CrewPod as usize] = 3;
        let cost = apply_piece(&mut world, 7, ModuleType::CrewPod as u8, EMPTY_SLOT + 2);
        assert_eq!(cost, -(3 * module_guard::MODULE_COST_SCALE as i32));
        assert_eq!(
            world.data.flagship.module_slots[7],
            ModuleType::CrewPod as u8
        );
        assert_eq!(world.data.flagship.module_slots[6], EMPTY_SLOT + 2);
        let refund = apply_piece(&mut world, 7, EMPTY_SLOT + 2, ModuleType::CrewPod as u8);
        assert_eq!(refund, 3 * module_guard::MODULE_COST_SCALE as i32);
        assert_eq!(world.data.flagship.module_slots[7], EMPTY_SLOT + 2);
        apply_piece(
            &mut world,
            0,
            ModuleType::PlanetLander as u8,
            EMPTY_SLOT + 3,
        );
        assert_eq!(world.data.flagship.num_landers, 1);
        apply_piece(
            &mut world,
            0,
            EMPTY_SLOT + 3,
            ModuleType::PlanetLander as u8,
        );
        assert_eq!(world.data.flagship.num_landers, 0);
    }
}
