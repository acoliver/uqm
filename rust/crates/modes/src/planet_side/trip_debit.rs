//! Crew admission and exactly-once settlement for a synchronous lander trip.

use super::runtime::{AdapterError, ShipStatusPort};
use super::session::ShipDelta;

pub struct TripDebit<S: ShipStatusPort> {
    ship: S,
    refund: Option<i16>,
}

impl<S: ShipStatusPort> TripDebit<S> {
    pub fn begin(mut ship: S, debit: &ShipDelta) -> Result<Self, AdapterError> {
        assert!(debit.crew < 0, "trip admission requires dispatched crew");
        ship.apply(debit)?;
        Ok(Self {
            ship,
            refund: Some(-debit.crew),
        })
    }
}

impl<S: ShipStatusPort> ShipStatusPort for TripDebit<S> {
    fn apply(&mut self, delta: &ShipDelta) -> Result<(), AdapterError> {
        assert!(self.refund.is_some(), "trip already settled");
        self.ship.apply(delta)?;
        self.refund = None;
        Ok(())
    }

    fn abort(&mut self) {
        assert!(self.refund.take().is_some(), "trip already settled");
        self.ship.abort();
    }
}

impl<S: ShipStatusPort> Drop for TripDebit<S> {
    fn drop(&mut self) {
        if let Some(crew) = self.refund.take() {
            self.ship
                .apply(&ShipDelta {
                    crew,
                    ..ShipDelta::default()
                })
                .unwrap_or_else(|error| panic!("trip admission refund failed: {error:?}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Ship<'a>(&'a RefCell<Vec<ShipDelta>>);
    impl ShipStatusPort for Ship<'_> {
        fn apply(&mut self, delta: &ShipDelta) -> Result<(), AdapterError> {
            self.0.borrow_mut().push(delta.clone());
            Ok(())
        }
    }

    fn debit() -> ShipDelta {
        ShipDelta {
            crew: -12,
            ..Default::default()
        }
    }

    #[test]
    fn unsettled_admission_refunds_only_the_dispatched_crew() {
        let changes = RefCell::new(Vec::new());
        let trip = TripDebit::begin(Ship(&changes), &debit()).unwrap();
        drop(trip);
        assert_eq!(
            changes.borrow().as_slice(),
            [
                debit(),
                ShipDelta {
                    crew: 12,
                    ..Default::default()
                }
            ]
        );
    }

    #[test]
    fn settlement_consumes_debit_before_later_device_failure() {
        for delta in [
            ShipDelta {
                crew: 9,
                element_mass: 3,
                ..Default::default()
            },
            ShipDelta {
                landers: -1,
                ..Default::default()
            },
        ] {
            let changes = RefCell::new(Vec::new());
            let mut trip = TripDebit::begin(Ship(&changes), &debit()).unwrap();
            trip.apply(&delta).unwrap();
            drop(trip);
            assert_eq!(changes.borrow().as_slice(), [debit(), delta]);
        }
    }

    #[test]
    fn explicit_abort_keeps_the_existing_no_writeback_contract() {
        let changes = RefCell::new(Vec::new());
        let mut trip = TripDebit::begin(Ship(&changes), &debit()).unwrap();
        trip.abort();
        drop(trip);
        assert_eq!(changes.borrow().as_slice(), [debit()]);
    }
}
