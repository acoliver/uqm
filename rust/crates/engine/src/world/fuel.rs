use super::{SisState, FUEL_TANK_SCALE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuelChange {
    pub before: u32,
    pub after: u32,
}
impl FuelChange {
    pub fn displayed_units_changed(self) -> bool {
        self.before / FUEL_TANK_SCALE != self.after / FUEL_TANK_SCALE
    }
}
impl SisState {
    pub fn change_fuel(&mut self, delta: i16, capacity: u32) -> FuelChange {
        let before = self.fuel_on_board;
        if delta != 0 {
            self.fuel_on_board = if delta < 0 && before <= (-i32::from(delta)) as u32 {
                0
            } else {
                before.wrapping_add(i32::from(delta) as u32).min(capacity)
            };
        }
        FuelChange {
            before,
            after: self.fuel_on_board,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn debit_clips_and_purchase_obeys_capacity() {
        let mut ship = SisState {
            fuel_on_board: 101,
            ..Default::default()
        };
        assert!(!ship.change_fuel(-1, 1000).displayed_units_changed());
        assert!(ship.change_fuel(-200, 1000).displayed_units_changed());
        assert_eq!(ship.fuel_on_board, 0);
        assert_eq!(ship.change_fuel(1100, 1000).after, 1000);
    }
}
