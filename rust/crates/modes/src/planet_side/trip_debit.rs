//! Crew admission and exactly-once settlement for a synchronous lander trip.

use super::runtime::{AdapterError, ShipStatusPort};
use super::session::ShipDelta;
use uqm_engine::battle::Cx;

pub struct TripDebit<'a, 'game, S: ShipStatusPort> {
    game: &'a mut Cx<'game>,
    ship: S,
    refund: Option<i16>,
}

impl<'a, 'game, S: ShipStatusPort> TripDebit<'a, 'game, S> {
    pub fn begin(
        game: &'a mut Cx<'game>,
        mut ship: S,
        debit: &ShipDelta,
    ) -> Result<Self, AdapterError> {
        assert!(debit.crew < 0, "trip admission requires dispatched crew");
        ship.apply(game, debit)?;
        Ok(Self {
            game,
            ship,
            refund: Some(-debit.crew),
        })
    }

    pub fn lend(&mut self) -> (&mut Cx<'game>, TripSettlement<'_, S>) {
        (
            self.game,
            TripSettlement {
                ship: &mut self.ship,
                refund: &mut self.refund,
            },
        )
    }
}

pub struct TripSettlement<'a, S> {
    ship: &'a mut S,
    refund: &'a mut Option<i16>,
}

impl<S: ShipStatusPort> ShipStatusPort for TripSettlement<'_, S> {
    fn apply(&mut self, game: &mut Cx<'_>, delta: &ShipDelta) -> Result<(), AdapterError> {
        assert!(self.refund.is_some(), "trip already settled");
        self.ship.apply(game, delta)?;
        *self.refund = None;
        Ok(())
    }

    fn abort(&mut self) {
        assert!(self.refund.take().is_some(), "trip already settled");
        self.ship.abort();
    }
}

impl<S: ShipStatusPort> Drop for TripDebit<'_, '_, S> {
    fn drop(&mut self) {
        if let Some(crew) = self.refund.take() {
            self.ship
                .apply(
                    self.game,
                    &ShipDelta {
                        crew,
                        ..ShipDelta::default()
                    },
                )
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
        fn apply(
            &mut self,
            _cx: &mut uqm_engine::battle::Cx<'_>,
            delta: &ShipDelta,
        ) -> Result<(), AdapterError> {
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
        let mut owner = uqm_engine::Game::new();
        let mut battle = uqm_engine::battle::Battle::new();
        let cx = &mut Cx::new(
            &mut battle,
            &mut owner.world,
            &mut owner.kernel,
            uqm_engine::math::random,
        );
        let changes = RefCell::new(Vec::new());
        let trip = TripDebit::begin(cx, Ship(&changes), &debit()).unwrap();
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
        let mut owner = uqm_engine::Game::new();
        let mut battle = uqm_engine::battle::Battle::new();
        let cx = &mut Cx::new(
            &mut battle,
            &mut owner.world,
            &mut owner.kernel,
            uqm_engine::math::random,
        );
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
            let mut trip = TripDebit::begin(cx, Ship(&changes), &debit()).unwrap();
            let (cx, mut settlement) = trip.lend();
            settlement.apply(cx, &delta).unwrap();
            drop(trip);
            assert_eq!(changes.borrow().as_slice(), [debit(), delta]);
        }
    }

    #[test]
    fn explicit_abort_keeps_the_existing_no_writeback_contract() {
        let mut owner = uqm_engine::Game::new();
        let mut battle = uqm_engine::battle::Battle::new();
        let cx = &mut Cx::new(
            &mut battle,
            &mut owner.world,
            &mut owner.kernel,
            uqm_engine::math::random,
        );
        let changes = RefCell::new(Vec::new());
        let mut trip = TripDebit::begin(cx, Ship(&changes), &debit()).unwrap();
        trip.lend().1.abort();
        drop(trip);
        assert_eq!(changes.borrow().as_slice(), [debit()]);
    }
}
