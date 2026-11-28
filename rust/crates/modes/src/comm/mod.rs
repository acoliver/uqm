//! Alien Communication System
//!
//! This module handles alien dialogue, response selection, animation
//! synchronization, and speech/subtitle playback.
//!
//! # Architecture
//!
//! One conversation runs synchronously on the game thread through its frame
//! loop (`hail::hail_alien` driving `ffi::rust_do_communication`): speech
//! playback through the engine track player, response selection, replay,
//! the conversation summary and teardown. The track player's phrase callbacks
//! are the only cross-thread boundary; they queue onto the conversation and
//! run on the game thread.

mod assets;
#[cfg(test)]
mod assets_tests;
pub(crate) mod comm_abi;
mod commanim_abi;
mod commglue_abi;
pub mod dispatch;
pub mod encounter;
pub mod ffi;
#[cfg(test)]
mod ffi_behavior_tests;
#[cfg(test)]
mod game_string_tests;
pub mod glue;
pub mod hail;
pub(crate) mod host;
mod input;
pub(crate) mod lifecycle;
pub(crate) mod live;
pub mod locdata;
mod oscill_abi;
pub mod phrase_state;
mod presentation;
pub use uqm_content::comm::races;
pub mod response;
pub mod segue;
pub mod sis_graphics;
#[cfg(test)]
mod sis_graphics_font_tests;
pub mod speech_graphics;
pub mod state;
pub mod talk_segue;
pub(crate) mod text_layout;
pub mod types;

pub use races::descriptor::{AnimationDescriptor, MAX_ANIMATIONS};

pub use response::{ResponseEntry, ResponseSystem};
pub use state::Comm;
pub use types::{CommData, CommError, CommIntroMode, CommResult};

#[cfg(test)]
pub(crate) fn with_test_context<R>(call: impl FnOnce(&mut uqm_engine::battle::Cx<'_>) -> R) -> R {
    let mut game = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    call(&mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut game.world,
        &mut game.kernel,
    ))
}

#[derive(Clone)]
pub struct CommOptions {
    pub oscilloscope: bool,
    pub slider: bool,
    pub window: Option<std::rc::Rc<std::cell::Cell<locdata::CRect>>>,
    pub intro: (u32, u32),
}
impl Default for CommOptions {
    fn default() -> Self {
        Self {
            oscilloscope: true,
            slider: true,
            window: None,
            intro: (0, 0),
        }
    }
}
