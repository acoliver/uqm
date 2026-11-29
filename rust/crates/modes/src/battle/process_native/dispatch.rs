//! Observation precedes invocation without retaining a borrow across a game hook.

pub use uqm_engine::battle::access::invoke;

pub(crate) fn record_spawn(
    ship: uqm_engine::collections::observation::SlotKey,
    side: i16,
    species: u32,
) {
    uqm_engine::collections::observation::record(|| {
        uqm_engine::collections::observation::Event::Spawn {
            ship,
            side,
            species,
        }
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
    use uqm_engine::collections::observation::{self, Event, SlotKey};

    fn key(slot: u16) -> SlotKey {
        SlotKey::fixture(u64::MAX, slot)
    }

    #[test]
    #[serial_test::serial]
    fn observes_before_call_and_preserves_result() {
        observation::enable();
        observation::drain();
        let result = invoke(123, Some(key(456)), || {
            let events = observation::drain();
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(
                        event,
                        Event::Hook {
                            callback: 123,
                            parent: Some(parent)
                        } if *parent == key(456)
                    ))
                    .count(),
                1
            );
            789
        });
        assert_eq!(result, 789);
        assert!(!observation::drain().iter().any(|event| matches!(
            event,
            Event::Hook {
                callback: 123,
                parent: Some(parent)
            } if *parent == key(456)
        )));
    }

    #[test]
    #[serial_test::serial]
    fn collision_order_reloads_hook_and_parent_after_first_callback() {
        use std::cell::Cell;
        observation::enable();
        for test_is_player in [false, true] {
            observation::drain();
            let callbacks = [Cell::new(1000), Cell::new(2000)];
            let parents = [Cell::new(key(100)), Cell::new(key(200))];
            let order = collision_order(test_is_player);
            assert_eq!(order, if test_is_player { [1, 0] } else { [0, 1] });
            let mut called = Vec::new();
            for index in order {
                let hook = callbacks[index].get();
                invoke(hook, Some(parents[index].get()), || {
                    called.push(hook);
                    callbacks[1 - index].set(3000);
                    parents[1 - index].set(key(300));
                });
            }
            assert_eq!(called, [if test_is_player { 2000 } else { 1000 }, 3000]);
            let hooks: Vec<_> = observation::drain()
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
                    (key(300), 3000)
                ]
            );
        }
    }

    #[test]
    #[serial_test::serial]
    fn spawn_record_preserves_owner_metadata() {
        observation::enable();
        observation::drain();
        record_spawn(key(42), 1, 17);
        let events = observation::drain();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    event,
                    Event::Spawn {
                        ship,
                        side: 1,
                        species: 17
                    } if *ship == key(42)
                ))
                .count(),
            1
        );
    }
}
