//! Copyable callbacks shared by legacy records and id-based consumers.

use super::{Cx, ElementId};
use crate::graphics::geometry::Point;

pub type ElementFn = fn(&mut Cx<'_>, ElementId);
pub type CollisionFn = fn(&mut Cx<'_>, ElementId, &mut Point, ElementId, &mut Point);

/// A stable-named element hook. Identity is the semantic ID, not the pointer.
#[derive(Clone, Copy, Debug)]
pub struct ElementHook {
    pub id: &'static str,
    pub call: ElementFn,
}

impl PartialEq for ElementHook {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for ElementHook {}

impl ElementHook {
    pub const fn new(id: &'static str, call: ElementFn) -> Self {
        Self { id, call }
    }
}

/// A stable-named collision hook. Identity is the semantic ID, not the pointer.
#[derive(Clone, Copy, Debug)]
pub struct CollisionHook {
    pub id: &'static str,
    pub call: CollisionFn,
}

impl PartialEq for CollisionHook {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for CollisionHook {}

impl CollisionHook {
    pub const fn new(id: &'static str, call: CollisionFn) -> Self {
        Self { id, call }
    }
}

pub fn animation_preprocess(cx: &mut Cx<'_>, e: ElementId) {
    let wait = cx.element(e).turn_wait();
    if wait > 0 {
        cx.element_mut(e).set_turn_wait(wait - 1);
    } else {
        let frame = cx.advance_frame(cx.element(e).current.image.frame.view());
        cx.set_frame(e, true, frame);
        cx.element_mut(e).flags |= 1 << 5;
        let wait = cx.element(e).thrust_wait();
        cx.element_mut(e).set_turn_wait(wait);
    }
}
