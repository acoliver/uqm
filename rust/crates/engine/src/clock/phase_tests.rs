use super::{days_in_month, is_leap_year};

#[test]
fn ticking_preserves_pauses_and_rolls_the_calendar_once() {
    let mut world = crate::World::new();
    let clock = &mut world.clock;
    clock.phase.year_index = 2000;
    clock.phase.month_index = 2;
    clock.phase.day_index = 28;
    clock.phase.day_in_ticks = 2;
    clock.phase.tick_count = 2;
    assert!(!clock.tick());
    assert_eq!(clock.phase.tick_count, 1);
    assert!(clock.tick());
    assert_eq!(
        (
            clock.phase.year_index,
            clock.phase.month_index,
            clock.phase.day_index
        ),
        (2000, 2, 29)
    );
    assert_eq!(clock.phase.tick_count, 2);
    clock.phase.day_in_ticks = 0;
    clock.phase.tick_count = 0;
    assert!(!clock.tick());
    assert_eq!(clock.phase.day_index, 29);
    clock.phase.day_in_ticks = 1;
    assert!(clock.tick());
    assert_eq!((clock.phase.month_index, clock.phase.day_index), (3, 1));
}

#[test]
fn supplied_clock_tick_uses_only_its_world_and_rolls_the_year() {
    let mut first = crate::World::new();
    let mut second = crate::World::new();
    for world in [&mut first, &mut second] {
        let clock = &mut world.clock;
        clock.phase.year_index = 2155;
        clock.phase.month_index = 12;
        clock.phase.day_index = 31;
        clock.phase.day_in_ticks = 2;
        clock.phase.tick_count = 1;
    }
    assert!(first.clock.tick());
    assert_eq!(first.clock.date(), (1, 1, 2156));
    assert_eq!(first.clock.phase.tick_count, 2);
    assert_eq!(second.clock.date(), (12, 31, 2155));
    assert_eq!(second.clock.phase.tick_count, 1);
    assert!(!first.clock.tick());
    assert_eq!(first.clock.phase.tick_count, 1);
    assert!(second.clock.tick());
    assert_eq!(second.clock.date(), (1, 1, 2156));
}

#[test]
fn supplied_clock_tick_does_not_advance_a_paused_clock() {
    let mut world = crate::World::new();
    let clock = &mut world.clock;
    clock.phase.year_index = 2156;
    clock.phase.month_index = 2;
    clock.phase.day_index = 28;
    clock.phase.day_in_ticks = 0;
    clock.phase.tick_count = 1;
    assert!(!world.clock.tick());
    assert_eq!(world.clock.date(), (2, 28, 2156));
    assert_eq!(world.clock.phase.tick_count, 0);
    assert!(!world.clock.tick());
    world.clock.phase.day_in_ticks = 1;
    assert!(world.clock.tick());
    assert_eq!(world.clock.date(), (2, 29, 2156));
}

#[test]
fn test_is_leap_year() {
    assert!(is_leap_year(2000));
    assert!(is_leap_year(2004));
    assert!(!is_leap_year(1900));
    assert!(!is_leap_year(2001));
}

#[test]
fn test_days_in_month() {
    assert_eq!(days_in_month(1, 2000), 31);
    assert_eq!(days_in_month(4, 2000), 30);
    assert_eq!(days_in_month(2, 2000), 29);
    assert_eq!(days_in_month(2, 2001), 28);
}
