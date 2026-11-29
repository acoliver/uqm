//! Hyperspace movement and encounter spawning.

use crate::battle::element::PLAYER_SHIP;
use crate::comm::dispatch::ONE_SHOT_ENCOUNTER;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::square_root;
use uqm_engine::species::ship::{MELNORME_SHIP, SLYLANDRO_SHIP};
use uqm_engine::world::activity::activity_flags::IN_BATTLE;
use uqm_engine::world::fleet::SPHERE_RADIUS_INCREMENT;
use uqm_engine::StoryKey;

fn move_axis(position: &mut i32, delta: i16, maximum: i32) -> i16 {
    *position -= delta as i32;
    if *position < 0 {
        let clipped = delta.wrapping_add(*position as i16);
        *position = 0;
        clipped
    } else if *position > maximum {
        let clipped = delta.wrapping_add((*position - maximum) as i16);
        *position = maximum;
        clipped
    } else {
        delta
    }
}

pub fn move_sis(
    cx: &mut uqm_engine::battle::Cx<'_>,
    dx: &mut i16,
    dy: &mut i16,
    geometry: super::hyper_units::Geometry,
) -> Option<uqm_engine::world::fuel::FuelChange> {
    let maximum_x = geometry.log_x(10000) - (geometry.log_x(1) >> 1) - 1;
    let maximum_y = geometry.log_y(-1) - (geometry.log_y(9998) >> 1) - 1;
    let mut x = move_axis(&mut cx.world.data.flagship.log_x, *dx, maximum_x);
    let mut y = move_axis(&mut cx.world.data.flagship.log_y, *dy, maximum_y);
    if x != *dx || y != *dy {
        *dx = x;
        *dy = y;
        let mut handle = cx.elements().tail();
        while let Some(element) = handle {
            if cx.element(element).flags & PLAYER_SHIP == 0 {
                handle = cx.elements().pred(element);
            } else {
                cx.element_mut(element).next.location = Point {
                    x: ((geometry.width() >> 1) - i32::from(x)) as i16,
                    y: ((geometry.height() >> 1) - i32::from(y)) as i16,
                };
                break;
            }
        }
    }
    let mut fuel_change = None;
    if cx.world.data.flagship.fuel_on_board != 0
        && cx.world.story_state(StoryKey::ARILOU_SPACE_SIDE) <= 1
    {
        x = x.wrapping_abs();
        y = y.wrapping_abs();
        cx.world.hyper_distance.dx = cx.world.hyper_distance.dx.wrapping_add(x as u16);
        cx.world.hyper_distance.dy = cx.world.hyper_distance.dy.wrapping_add(y as u16);
        let adjusted_x = geometry.universe_x(16 * i32::from(cx.world.hyper_distance.dx)) as u32;
        let adjusted_y = (9999
            - i32::from(geometry.universe_y(16 * i32::from(cx.world.hyper_distance.dy))))
            as u32;
        let distance = square_root(
            adjusted_x
                .wrapping_mul(adjusted_x)
                .wrapping_add(adjusted_y.wrapping_mul(adjusted_y)),
        )
        .wrapping_add(cx.world.hyper_distance.extra);
        let mut ticks = distance >> 4;
        if ticks > u16::from(cx.world.hyper_distance.ticks) {
            let capacity = crate::ui::sis::capacity::fuel_capacity(&cx.world.data.flagship);
            fuel_change = Some(cx.world.data.flagship.change_fuel(
                i16::from(cx.world.hyper_distance.ticks) - ticks as i16,
                capacity,
            ));
            if ticks > 255 {
                cx.world.hyper_distance.dx = 0;
                cx.world.hyper_distance.dy = 0;
                cx.world.hyper_distance.extra = distance & 15;
                ticks = 0;
            }
            cx.world.hyper_distance.ticks = ticks as u8;
        }
    }
    fuel_change
}

const PERCENT: [u16; 24] = [
    20, 0, 0, 20, 40, 0, 20, 40, 60, 40, 40, 60, 0, 30, 60, 40, 2, 30, 70, 0, 0, 70, 60, 0,
];

/// Spatial checks come first; only an eligible sphere consumes a game draw.
pub fn check_hyperspace_encounter(
    world: &mut uqm_engine::World,
    geometry: super::hyper_units::Geometry,
) {
    let universe = Point {
        x: geometry.universe_x(world.data.flagship.log_x),
        y: geometry.universe_y(world.data.flagship.log_y),
    };
    let mut handle = world.avail_races_ref().head();
    let mut race = 0usize;
    while let Some(id) = handle {
        if world.activity() & IN_BATTLE == 0 {
            break;
        }
        let fleets = world.avail_races_ref();
        let fleet = *fleets.get(id);
        handle = fleets.succ(id);
        let mut radius = fleet.actual_strength;
        if radius != 0 {
            let mut flags = 0;
            let mut percent = PERCENT[race];
            if radius != u16::MAX {
                radius = ((radius as u32 * SPHERE_RADIUS_INCREMENT) >> 1) as u16;
            } else {
                radius = 20000;
                if race == SLYLANDRO_SHIP as usize {
                    flags = ONE_SHOT_ENCOUNTER;
                    percent = if (world.story_state(StoryKey::STARBASE_AVAILABLE) as u8) == 0 {
                        100
                    } else {
                        percent * (world.story_state(StoryKey::SLYLANDRO_MULTIPLIER) as u8) as u16
                    };
                } else if race == MELNORME_SHIP as usize
                    && (world.data.flagship.fuel_on_board == 0
                        || (world.story_state(StoryKey::USED_BROADCASTER) as u8) != 0)
                    && (world.story_state(StoryKey::MELNORME_ANGER) as u8) < 3
                {
                    percent = if (world.story_state(StoryKey::USED_BROADCASTER) as u8) == 0 {
                        30
                    } else {
                        100
                    };
                    flags = ONE_SHOT_ENCOUNTER;
                }
                if world
                    .encounters_ref()
                    .find(|encounter| usize::from(encounter.race_id) == race)
                    .is_some()
                {
                    percent = 0;
                }
                if percent == 100 && race == MELNORME_SHIP as usize {
                    world.set_story_state(StoryKey::BROADCASTER_RESPONSE, 1);
                }
            }
            let dx = universe.x.wrapping_sub(fleet.loc.x).wrapping_abs() as u16;
            let dy = universe.y.wrapping_sub(fleet.loc.y).wrapping_abs() as u16;
            if dx < radius
                && dy < radius
                && dx as u32 * dx as u32 + dy as u32 * (dy as u32) < radius as u32 * radius as u32
                && (world.random.next_random() as u16 % 100) < percent
            {
                let mut encounters = world.encounters();
                if let Some(id) = encounters.alloc() {
                    let current = encounters.get_mut(id);
                    current.origin = fleet.loc;
                    current.radius = radius;
                    current.flags = flags;
                    current.race_id = race as u8;
                    encounters.put(id);
                }
            }
        }
        race += 1;
    }
    world.set_story_state(StoryKey::USED_BROADCASTER, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_clipping_returns_the_actual_displacement() {
        let mut position = 2;
        assert_eq!(move_axis(&mut position, 5, 100), 2);
        assert_eq!(position, 0);
        position = 98;
        assert_eq!(move_axis(&mut position, -5, 100), -2);
        assert_eq!(position, 100);
        assert_eq!(move_axis(&mut position, 7, 100), 7);
        assert_eq!(position, 93);
    }

    fn movement_game(fuel: u32, side: u32) -> uqm_engine::Game {
        let mut game = uqm_engine::Game::new();
        game.world.story = Some(uqm_engine::world::story::StoryState::new());
        game.world
            .set_story_state(StoryKey::ARILOU_SPACE_SIDE, side);
        game.world.data.flagship.fuel_on_board = fuel;
        game.world.data.flagship.log_x = 100000;
        game.world.data.flagship.log_y = 100000;
        game.world.hyper_distance.ticks = 1;
        game
    }

    fn move_retained(game: &mut uqm_engine::Game, mut dx: i16, mut dy: i16) -> Vec<i16> {
        let mut battle = uqm_engine::battle::Battle::new();
        let mut cx = uqm_engine::battle::Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        let moved: Vec<i16> = move_sis(
            &mut cx,
            &mut dx,
            &mut dy,
            super::super::hyper_units::Geometry::new((320, 240)),
        )
        .map(|change| (change.after as i32 - change.before as i32) as i16)
        .into_iter()
        .collect();
        assert_eq!(cx.world.random.seed(), rng_before, "movement RNG");
        moved
    }

    #[test]
    fn retained_movement_keeps_initial_tick_and_skips_fuel_outside_hyperspace() {
        let mut game = movement_game(1000, 0);
        assert!(move_retained(&mut game, 1, -1).is_empty());
        assert_eq!(
            (
                game.world.hyper_distance.dx,
                game.world.hyper_distance.dy,
                game.world.hyper_distance.ticks
            ),
            (1, 1, 1)
        );
        for (fuel, side) in [(0, 0), (1000, 2), (1000, 3)] {
            let mut game = movement_game(fuel, side);
            assert!(move_retained(&mut game, 2000, -1000).is_empty());
            assert_eq!(
                (
                    game.world.data.flagship.log_x,
                    game.world.data.flagship.log_y
                ),
                (98000, 101000)
            );
            assert_eq!(
                (
                    game.world.hyper_distance.dx,
                    game.world.hyper_distance.dy,
                    game.world.hyper_distance.ticks
                ),
                (0, 0, 1)
            );
        }
    }

    #[test]
    fn fuel_debit_and_residual_rollover_commit_without_a_presenter() {
        let mut game = movement_game(1000, 0);
        assert_eq!(move_retained(&mut game, 2000, 0), vec![-124]);
        assert_eq!(
            (
                game.world.hyper_distance.ticks,
                game.world.data.flagship.fuel_on_board
            ),
            (125, 876)
        );
        let mut game = movement_game(1000, 0);
        assert_eq!(move_retained(&mut game, 5001, 0), vec![-312]);
        assert_eq!(
            (
                game.world.hyper_distance.dx,
                game.world.hyper_distance.dy,
                game.world.hyper_distance.extra,
                game.world.hyper_distance.ticks
            ),
            (0, 0, 1, 0)
        );
        assert_eq!(move_retained(&mut game, 20, 0), vec![-1]);
    }

    #[test]
    fn clipped_movement_repositions_the_last_player_ship_with_actual_deltas() {
        let mut game = movement_game(0, 0);
        game.world.data.flagship.log_x = 2;
        game.world.data.flagship.log_y = 3;
        game.kernel.reset_element_capacity(2);
        let mut battle = uqm_engine::battle::Battle::new();
        let mut cx = uqm_engine::battle::Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        let ship = cx.alloc_element().unwrap();
        cx.element_mut(ship).flags = PLAYER_SHIP;
        cx.put(ship);
        let other = cx.alloc_element().unwrap();
        cx.put(other);
        let (mut dx, mut dy) = (5, 6);
        assert!(move_sis(
            &mut cx,
            &mut dx,
            &mut dy,
            super::super::hyper_units::Geometry::new((320, 240)),
        )
        .is_none());
        assert_eq!((dx, dy), (2, 3));
        assert_eq!(
            (cx.world.data.flagship.log_x, cx.world.data.flagship.log_y),
            (0, 0)
        );
        assert_eq!(
            (
                cx.element(ship).next.location.x,
                cx.element(ship).next.location.y
            ),
            (4094, 3837)
        );
        assert_eq!(
            (
                cx.element(other).next.location.x,
                cx.element(other).next.location.y
            ),
            (0, 0)
        );
        assert_eq!(cx.world.random.seed(), rng_before, "movement RNG");
    }
}
