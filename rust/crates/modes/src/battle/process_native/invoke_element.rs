//! One observation per native element callback.

use uqm_engine::battle::{Cx, ElementHook, ElementId};

pub fn invoke_element(cx: &mut Cx<'_>, hook: ElementHook, element: ElementId) {
    match hook {
        ElementHook::Native(callback) => {
            let parent = cx.element_parent_key(element);
            super::dispatch::invoke(callback as usize, parent, || callback(cx, element));
        }
    }
}
