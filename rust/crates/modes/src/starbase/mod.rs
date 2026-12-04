//! Shared starbase rules and rendering used by the live campaign screens.

pub mod draw;
pub mod fuel;
pub mod gfx;
pub mod graphics;
pub mod ids;
pub mod input;
pub mod module_chooser;
pub mod module_guard;
pub mod shipyard;
pub mod sis_modules;
pub mod starbase_menu;
pub mod visit;

pub use fuel::{
    change_fuel_quantity, round_fuel_on_outfit_entry, FuelChange, FuelError, FuelKey, FuelRuState,
    GaugeDelta,
};
pub use input::MenuPulses;
pub use module_guard::{
    check_module_purchase, check_module_removal, module_price, ModuleBlock, ModuleCheck,
    ModuleCosts, ModuleCostsError, ShipLoad, SlotIndexOutOfRange,
};
pub use sis_modules::{
    fuel_bar_layout, FuelBar, FuelLayoutError, ModuleSlot, ModuleSlots, ModuleSlotsError,
    ModuleType,
};
pub use starbase_menu::{
    MenuCommand, StarbaseFrameInput, StarbaseMenu, StarbaseState, StarbaseStep,
};
pub use visit::{
    cleanup_after_starbase, entry_time_passage, CleanupOutcome, TimePassage, IN_STARBASE_MARK,
    LOST_DAYS,
};
