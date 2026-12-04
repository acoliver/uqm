//! Picker reads borrow the caller's retained fleet authority.
use uqm_engine::{
    battle::{link_queue::*, ShipId},
    Kernel,
};

pub(crate) fn last_ship(kernel: &Kernel, side: usize) -> Option<ShipId> {
    let queue = kernel.ships_ref(side);
    queue.tail().map(|id| queue.ship_id(id))
}

pub(crate) fn ship_value(kernel: &Kernel, id: ShipId) -> PickShip {
    let queue = kernel.ships_ref(id.side() as usize);
    queue.get(queue.link(id))
}

/// The campaign side's ships in link order; the flagship is the tail.
pub(crate) fn roster(kernel: &Kernel) -> impl Iterator<Item = ShipId> + '_ {
    let queue = kernel.ships_ref(0);
    let mut next = queue.head();
    std::iter::from_fn(move || {
        let id = next?;
        next = queue.succ(id);
        Some(queue.ship_id(id))
    })
}

pub(crate) fn with_ship_resources<R>(
    kernel: &Kernel,
    ship: ShipId,
    read: impl FnOnce(PickerResources<'_>) -> R,
) -> R {
    let queue = kernel.ships_ref(ship.side() as usize);
    read(queue.resources(queue.link(ship)))
}
