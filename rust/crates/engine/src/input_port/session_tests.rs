use super::*;
use std::{cell::Cell, rc::Rc};

#[test]
fn two_sessions_own_hooks_and_release_slot_borrows_before_reentry() {
    let first = InputSession::default();
    let second = InputSession::default();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let nested = first.clone();
    first.install_callback(InputFrameHook::new(move |_, controls| {
        count.set(count.get() + 1);
        let _scope = nested.scoped_callback(None);
        assert!(nested.callback().is_none());
        controls.set_paused(true);
    }));
    first.callback().unwrap().call(&mut |_| {}, &first);
    assert_eq!(calls.get(), 1);
    assert!(first.paused());
    assert!(!second.paused());
    assert!(first.callback().is_some());
    assert!(second.callback().is_none());
    first.clear_callback();
}

#[test]
fn scopes_restore_in_order_on_unwind_and_release_captures_on_retirement() {
    let input = InputSession::default();
    let capture = Rc::new(Cell::new(0));
    let weak = Rc::downgrade(&capture);
    input.install_callback(InputFrameHook::new(move |_, _| capture.set(1)));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _scope = input.scoped_callback(None);
        assert!(input.callback().is_none());
        panic!("scope unwind");
    }));
    assert!(result.is_err());
    input.callback().unwrap().call(&mut |_| {}, &input);
    assert_eq!(weak.upgrade().unwrap().get(), 1);
    let scope = input.scoped_callback(None);
    input.retire_callbacks();
    assert!(weak.upgrade().is_none());
    drop(scope);
    assert!(input.callback().is_none());
}

#[test]
fn dropping_a_scope_after_its_owner_never_restores_detached_work() {
    let input = InputSession::default();
    let capture = Rc::new(());
    let weak = Rc::downgrade(&capture);
    input.install_callback(InputFrameHook::new(move |_, _| {
        let _ = &capture;
    }));
    let scope = input.scoped_callback(None);
    drop(input);
    assert!(weak.upgrade().is_none());
    drop(scope);
}

#[test]
#[should_panic(expected = "input callback already installed")]
fn installing_over_a_live_hook_fails() {
    let input = InputSession::default();
    input.install_callback(InputFrameHook::new(|_, _| {}));
    input.install_callback(InputFrameHook::new(|_, _| {}));
}

#[test]
fn expired_scope_cannot_restore_over_a_restarted_session() {
    let input = InputSession::default();
    input.install_callback(InputFrameHook::new(|_, _| panic!("expired callback")));
    let old = input.scoped_callback(None);
    input.retire_callbacks();
    input.start_callbacks();
    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    input.install_callback(InputFrameHook::new(move |_, _| {
        counter.set(counter.get() + 1)
    }));
    drop(old);
    input.callback().unwrap().call(&mut |_| {}, &input);
    assert_eq!(calls.get(), 1);
    input.clear_callback();
}

#[test]
fn a_hook_can_remove_itself_before_nested_dispatch() {
    let input = InputSession::default();
    let owner = input.clone();
    input.install_callback(InputFrameHook::new(move |_, controls| {
        owner.clear_callback();
        assert!(owner.callback().is_none());
        controls.set_paused(true);
    }));
    input.callback().unwrap().call(&mut |_| {}, &input);
    assert!(input.callback().is_none());
    assert!(input.paused());
}
