//! Observation precedes invocation without retaining a borrow across a game hook.

pub use uqm_engine::battle::access::invoke;
use uqm_engine::collections::observation::{Event, Sink, SlotKey};

pub(crate) fn record_spawn(trace: &Sink, ship: SlotKey, side: i16, species: u32) {
    trace.record(|| Event::Spawn {
        ship,
        side,
        species,
    });
}

pub(crate) fn collision_order(test_is_player: bool) -> [usize; 2] {
    if test_is_player {
        [1, 0]
    } else {
        [0, 1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(slot: u16) -> SlotKey {
        SlotKey::fixture(u64::MAX, slot)
    }

    fn observed<R>(body: impl FnOnce(&mut uqm_engine::battle::Cx<'_>) -> R) -> (Sink, R) {
        let trace = Sink::recording();
        let mut game = uqm_engine::Game::new();
        game.kernel.install_trace(trace.clone());
        let result = game.with_context(body);
        (trace, result)
    }

    #[test]
    fn observes_before_call_and_preserves_result() {
        let (trace, result) = observed(|cx| {
            invoke(cx, "test_hook", Some(key(456)), |cx| {
                let events = cx.kernel.trace().drain();
                assert_eq!(
                    events
                        .iter()
                        .filter(|event| matches!(
                            event,
                            Event::Hook {
                                callback: "test_hook",
                                parent: Some(parent)
                            } if *parent == key(456)
                        ))
                        .count(),
                    1
                );
                789
            })
        });
        assert_eq!(result, 789);
        assert!(!trace.drain().iter().any(|event| matches!(
            event,
            Event::Hook {
                callback: "test_hook",
                parent: Some(parent)
            } if *parent == key(456)
        )));
    }

    #[test]
    fn collision_order_reloads_hook_and_parent_after_first_callback() {
        use std::cell::Cell;
        for test_is_player in [false, true] {
            let callbacks = [Cell::new("hook_a"), Cell::new("hook_b")];
            let parents = [Cell::new(key(100)), Cell::new(key(200))];
            let order = collision_order(test_is_player);
            assert_eq!(order, if test_is_player { [1, 0] } else { [0, 1] });
            let mut called = Vec::new();
            let (trace, ()) = observed(|cx| {
                for index in order {
                    let hook = callbacks[index].get();
                    invoke(cx, hook, Some(parents[index].get()), |_| {
                        called.push(hook);
                        callbacks[1 - index].set("hook_b");
                        parents[1 - index].set(key(300));
                    });
                }
            });
            assert_eq!(
                called,
                [if test_is_player { "hook_b" } else { "hook_a" }, "hook_b"]
            );
            let hooks: Vec<_> = trace
                .drain()
                .into_iter()
                .filter_map(|event| match event {
                    Event::Hook {
                        parent: Some(parent),
                        callback,
                    } => Some((parent, callback)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                hooks,
                [
                    (key(if test_is_player { 200 } else { 100 }), called[0]),
                    (key(300), "hook_b")
                ]
            );
        }
    }

    #[test]
    fn spawn_record_preserves_owner_metadata() {
        let trace = Sink::recording();
        record_spawn(&trace, key(42), 1, 17);
        record_spawn(&Sink::default(), key(43), 0, 18);
        let events = trace.drain();
        assert!(matches!(
            events.as_slice(),
            [Event::Spawn {
                ship,
                side: 1,
                species: 17
            }] if *ship == key(42)
        ));
    }
}
