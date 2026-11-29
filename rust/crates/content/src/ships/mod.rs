//! Species content: one authored definition per species, the descriptor loader
//! and the sorted melee catalog.

pub mod hook_registry;
mod loader;
pub use loader::load_descriptor;
pub mod catalog;
pub mod native;
pub mod queue;
pub mod races;
