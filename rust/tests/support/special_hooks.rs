#![allow(dead_code)]
use uqm_engine::collections::observation::Event;

/// Counts the `special` activations of `race` among observed events.
pub fn count(events: &[Event], race: &str) -> usize {
    let name = format!("ships::races::{race}_native::special");
    events
        .iter()
        .filter(|event| matches!(event, Event::Hook { callback, .. } if *callback == name))
        .count()
}
