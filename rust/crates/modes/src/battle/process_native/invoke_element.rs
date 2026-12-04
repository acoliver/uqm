//! One observation per native element callback.

use uqm_engine::battle::{Cx, ElementHook, ElementId};

pub fn invoke_element(cx: &mut Cx<'_>, hook: ElementHook, element: ElementId) {
    let parent = cx.element_parent_key(element);
    super::dispatch::invoke(cx, hook.id, parent, |cx| (hook.call)(cx, element));
}
