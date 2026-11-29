//! Copyable callbacks shared by legacy records and id-based consumers.

use super::{Cx, ElementId};
use crate::graphics::geometry::Point;

pub type ElementFn = fn(&mut Cx<'_>, ElementId);
pub type CollisionFn = fn(&mut Cx<'_>, ElementId, &mut Point, ElementId, &mut Point);

#[derive(Clone, Copy, Debug)]
pub enum ElementHook {
    Native(ElementFn),
}

#[derive(Clone, Copy, Debug)]
pub enum CollisionHook {
    Native(CollisionFn),
}

impl ElementHook {
    pub fn address(self) -> usize {
        match self {
            Self::Native(f) => f as usize,
        }
    }
}
impl CollisionHook {
    pub fn address(self) -> usize {
        match self {
            Self::Native(f) => f as usize,
        }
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
