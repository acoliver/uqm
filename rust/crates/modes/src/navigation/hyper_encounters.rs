//! Hyperspace encounter elements, transition animation, tracking and radar.
use super::get;
use super::hyper_transition::{init_transition, sis_element};
use super::hyper_units::Geometry;
use crate::battle::element::{
    APPEARING, CHANGING, DISAPPEARING, FINITE_LIFE, IGNORE_SIMILAR, IGNORE_VELOCITY,
    NEUTRAL_PLAYER_NUM, NONSOLID, PLAYER_SHIP,
};
use crate::comm::dispatch::{ENCOUNTER_REFORMING, MAX_HYPER_SHIPS, ONE_SHOT_ENCOUNTER};
use uqm_engine::battle::hooks::animation_preprocess;
use uqm_engine::battle::views::{FrameSelection as Frame, Frames};
use uqm_engine::battle::EMPTY_PRIMITIVE;
use uqm_engine::battle::STAMP_PRIMITIVE;
use uqm_engine::battle::{CollisionHook, ElementHook};
use uqm_engine::battle::{Cx, ElementId};
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::arctan as ARCTAN;
use uqm_engine::math::{cosine, sine};
use uqm_engine::world::activity::activity_flags::IN_BATTLE;
use uqm_engine::world::queues::EncounterRecord;
use uqm_engine::StoryKey;

const MAKEUP: [u8; 23] = [
    0x51, 0, 0, 0x51, 0x51, 0, 0x51, 0x51, 0x51, 0x51, 0x51, 0x51, 0x11, 0x51, 0x51, 0x51, 0x11,
    0x51, 0x51, 0x51, 0, 0x51, 0x51,
];
const SPEED: [i16; 23] = [
    40, 27, 24, 40, 40, 35, 48, 40, 50, 30, 21, 30, 40, 20, 25, 27, 60, 18, 30, 40, 36, 30, 30,
];
pub(super) const XOFFS: i16 = (63 * 12 + 63 * 4) / 2;
pub(super) const YOFFS: i16 = (50 * 12 + 50 * 4) / 2;

pub(super) fn allocate(cx: &mut Cx<'_>, point: Point) -> Option<ElementId> {
    let geometry = Geometry::new(cx.screen_dimensions());
    let element = cx.alloc_element()?;
    cx.element_mut(element).player = NEUTRAL_PLAYER_NUM;
    cx.element_mut(element).flags = CHANGING | FINITE_LIFE;
    cx.element_mut(element).life = 1;
    cx.element_mut(element).mass = 1;
    let lx = geometry.log_x(point.x) + (geometry.width() >> 1) - cx.world.data.flagship.log_x;
    let ly = geometry.log_y(point.y) + (geometry.height() >> 1) - cx.world.data.flagship.log_y;
    cx.element_mut(element).current.location = Point {
        x: wrap(lx, geometry.width()),
        y: wrap(ly, geometry.height()),
    };
    cx.primitive_style_mut(element).kind = STAMP_PRIMITIVE;
    let side = get(cx.world, StoryKey::ARILOU_SPACE_SIDE) >> 1;
    let source = &cx.kernel.hyperstars[1 + usize::from(side)];
    let frames = Frames::retain_shared(
        &cx.kernel.renderer,
        uqm_engine::battle::views::SharedFrames::Hyperspace(side),
        std::slice::from_ref(source),
    );
    let frame = Frame::retain(&cx.kernel.renderer, *source);
    cx.set_single_frames(element, frames, frame);
    Some(element)
}
fn wrap(value: i32, limit: i32) -> i16 {
    if value < 0 {
        (value + limit) as i16
    } else if value >= limit {
        (value - limit) as i16
    } else {
        value as i16
    }
}

pub(super) fn ambient(cx: &mut Cx<'_>) {
    let geometry = Geometry::new(cx.screen_dimensions());
    let Some(element) = cx.alloc_element() else {
        return;
    };
    cx.element_mut(element).player = NEUTRAL_PLAYER_NUM;
    cx.element_mut(element).flags = APPEARING | FINITE_LIFE | NONSOLID;
    cx.primitive_style_mut(element).kind = STAMP_PRIMITIVE;
    cx.element_mut(element).pre = Some(ElementHook::new(
        "battle::ship_native::animation_preprocess",
        animation_preprocess,
    ));
    let random = cx.random();
    let dx = (random as u8 as i32 % geometry.space_width) - (geometry.space_width >> 1);
    let dy = ((random >> 8) as u8 as i32 % geometry.space_height) - (geometry.space_height >> 1);
    cx.element_mut(element).current.location = Point {
        x: ((geometry.width() >> 1) + (dx << 2)) as i16,
        y: ((geometry.height() >> 1) + (dy << 2)) as i16,
    };
    let stars = cx.kernel.stars_in_space;
    let frames = Frames::retain_shared(
        &cx.kernel.renderer,
        uqm_engine::battle::views::SharedFrames::Stars,
        std::slice::from_ref(&cx.kernel.stars_in_space),
    );
    cx.set_single_frames(element, frames, Frame::retain(&cx.kernel.renderer, stars));
    if (random >> 16) & 7 != 0 {
        cx.element_mut(element).life = 14;
        cx.set_frame(element, false, Frame::retain(&cx.kernel.renderer, stars));
    } else {
        cx.element_mut(element).life = 12;
        cx.set_frame(
            element,
            false,
            cx.absolute_frame(Frame::retain(&cx.kernel.renderer, stars).view(), 14),
        );
    }
    let head = cx.elements().head();
    cx.insert_before(element, head);
}
pub fn transition(cx: &mut uqm_engine::battle::Cx<'_>, element: uqm_engine::battle::ElementId) {
    cx.element_mut(element).flags &= !DISAPPEARING;
    cx.element_mut(element).life = 1;
    let state = cx.element(element);
    if state.turn != 0 {
        cx.element_mut(element).turn -= 1;
    } else {
        if state.hits != 0 {
            let frame = cx.retreat_frame(state.current.image.frame.view());
            cx.set_frame(element, true, frame);
        } else {
            let frame = cx.advance_frame(state.current.image.frame.view());
            if frame != cx.element_frame_set_first(element, false).to_owned() {
                cx.set_frame(element, true, frame);
            } else {
                cx.element_mut(element).death = None;
            }
        }
        cx.element_mut(element).turn = 1;
    }
}
pub fn collision(
    cx: &mut Cx<'_>,
    source: ElementId,
    _: &mut Point,
    ship: ElementId,
    _: &mut Point,
) {
    if cx.element(ship).flags & PLAYER_SHIP == 0 || cx.world.activity() & IN_BATTLE == 0 {
        return;
    }
    init_transition(cx, source, ship, 0);
    let mut next = cx.world.encounters_ref().head();
    while let Some(id) = next {
        let encounters = cx.world.encounters_ref();
        let encounter = *encounters.get(id);
        next = encounters.succ(id);
        if let Some(element) = encounter_element(cx, &encounter) {
            cx.element_mut(element).flags |= NONSOLID | IGNORE_SIMILAR;
        }
    }
    let target = sis_element(cx);
    cx.set_target(source, target);
    cx.element_mut(source).velocity.zero();
}
/// The element an encounter shows; it must not outlive its element.
pub(super) fn encounter_element(cx: &Cx<'_>, encounter: &EncounterRecord) -> Option<ElementId> {
    let element = encounter.h_element?;
    assert!(
        cx.elements().contains(element),
        "encounter element {element:?} was retired"
    );
    Some(element)
}
fn populate_ships(cx: &mut Cx<'_>, encounter: &mut EncounterRecord) {
    let race = encounter.race_id as usize;
    let makeup = MAKEUP[race];
    let mut ships = makeup & 15;
    for _ in 0..((makeup >> 4) - ships) {
        if cx.random() as u16 % 100 < 50 {
            ships += 1;
        }
    }
    ships = ships.min(MAX_HYPER_SHIPS as u8);
    encounter.num_ships = ships;
    let fleets = cx.world.avail_races_ref();
    let id = fleets
        .at(race)
        .unwrap_or_else(|| panic!("hyperspace encounter fleet"));
    let fleet = fleets.get(id);
    for i in 0..ships as usize {
        let brief = &mut encounter.ship_list[i];
        brief.race_id = race as u8;
        brief.crew_level = fleet.crew_level;
        brief.max_crew = fleet.max_crew;
        brief.max_energy = fleet.max_energy;
    }
}
fn add(cx: &mut Cx<'_>, encounter: &mut EncounterRecord, universe: Point) -> Option<ElementId> {
    let geometry = Geometry::new(cx.screen_dimensions());
    if get(cx.world, StoryKey::ARILOU_SPACE_SIDE) >= 2 {
        return None;
    }
    if encounter.flags & ENCOUNTER_REFORMING != 0 {
        encounter.flags &= !ENCOUNTER_REFORMING;
        encounter.transition_state = 100;
        if encounter.flags & ONE_SHOT_ENCOUNTER != 0 || encounter.num_ships == 0 {
            return None;
        }
    }
    let new = encounter.num_ships == 0;
    let mut point = encounter.loc_pt;
    if new {
        populate_ships(cx, encounter);
        loop {
            let random = cx.random();
            point = Point {
                x: (universe.x as i32 + (random as u16 % (XOFFS as u16 * 2)) as i32 - XOFFS as i32)
                    .clamp(0, 9999) as i16,
                y: (universe.y as i32 + ((random >> 16) % (YOFFS as u32 * 2)) as i32 - YOFFS as i32)
                    .clamp(0, 9999) as i16,
            };
            let dx = point.x.wrapping_sub(encounter.origin.x) as i64;
            let dy = point.y.wrapping_sub(encounter.origin.y) as i64;
            if dx * dx + dy * dy <= encounter.radius as i64 * encounter.radius as i64 {
                break;
            }
        }
        encounter.loc_pt = point;
        encounter.log_x = geometry.log_x(point.x);
        encounter.log_y = geometry.log_y(point.y);
    }
    let handle = allocate(cx, point);
    if let Some(element) = handle {
        let mut i = encounter.transition_state;
        if i != 0 || new {
            if i < 0 {
                i = -i;
                cx.element_mut(element).hits = 1;
            }
            if i == 0 || i > 9 {
                i = 9;
            }
            cx.set_frame(
                element,
                false,
                cx.relative_frame(cx.element_frame_set_first(element, false), -i),
            );
            cx.element_mut(element).death = Some(ElementHook::new(
                "navigation::hyper_encounters::transition",
                transition,
            ));
        } else {
            cx.set_frame(
                element,
                false,
                cx.retreat_frame(cx.element_frame_set_first(element, false)),
            );
        }
        cx.element_mut(element).turn = 1;
        cx.element_mut(element).pre = None;
        cx.element_mut(element).post = None;
        cx.element_mut(element).collide = Some(CollisionHook::new(
            "navigation::hyper_encounters::collision",
            collision,
        ));
        cx.setup_element(element);
        cx.set_intersect_frame(
            element,
            cx.retreat_frame(Frame::retain(&cx.kernel.renderer, cx.kernel.stars_in_space).view()),
        );
        cx.primitive_style_mut(element).kind = EMPTY_PRIMITIVE;
        cx.element_mut(element).flags |= NONSOLID | IGNORE_VELOCITY;
        let tail = cx.elements().tail();
        cx.insert_before(element, tail);
    }
    encounter.h_element = handle;
    handle
}
fn process(
    cx: &mut Cx<'_>,
    encounter: &mut EncounterRecord,
    universe: Point,
    ox: i16,
    oy: i16,
    stamp: &mut Point,
) -> bool {
    let geometry = Geometry::new(cx.screen_dimensions());
    if encounter.h_element.is_none() && add(cx, encounter, universe).is_none() {
        return false;
    }
    let element = encounter_element(cx, encounter).unwrap_or_else(|| panic!("encounter element"));
    if cx.element_mut(element).death.is_some() {
        if encounter.transition_state != 0 && cx.element_mut(element).turn == 0 {
            encounter.transition_state -= 1;
            if encounter.transition_state >= 9 {
                cx.element_mut(element).turn += 1;
            } else if encounter.transition_state == -9 {
                cx.element_mut(element).death = None;
                return false;
            } else {
                cx.primitive_style_mut(element).kind = STAMP_PRIMITIVE;
            }
        }
    } else {
        cx.element_mut(element).life = 1;
        let components = cx.element_mut(element).velocity.get_next_components(1);
        let (mut dx, mut dy) = (components.0 as i16, components.1 as i16);
        if cx.element_mut(element).thrust != 0 {
            cx.element_mut(element).thrust -= 1;
        } else if cx.target(element).is_none() {
            let mut facing = (cx.element_mut(element).velocity.travel_angle + 2) >> 2;
            let target = (ARCTAN(
                universe.x.wrapping_sub(encounter.loc_pt.x),
                universe.y.wrapping_sub(encounter.loc_pt.y),
            ) + 2)
                >> 2;
            let delta = facing.wrapping_sub(target) & 15;
            if delta != 0 || (dx == 0 && dy == 0) {
                let mut speed = SPEED[encounter.race_id as usize] * 16;
                if delta < 8 {
                    facing = facing.wrapping_sub(1);
                } else {
                    facing = facing.wrapping_add(1);
                }
                if (delta + 2) & 15 > 4 {
                    if delta < 8 {
                        facing = facing.wrapping_sub(1);
                    } else {
                        facing = facing.wrapping_add(1);
                    }
                    speed >>= 1;
                }
                let angle = facing.wrapping_shl(2);
                cx.element_mut(element).velocity.set_components(
                    i32::from(cosine(i32::from(angle), speed as i32)),
                    i32::from(sine(i32::from(angle), speed as i32)),
                );
                let components = cx.element_mut(element).velocity.get_next_components(1);
                (dx, dy) = (components.0 as i16, components.1 as i16);
                cx.element_mut(element).thrust = 3;
            }
        }
        encounter.log_x += dx as i32;
        encounter.log_y -= dy as i32;
        encounter.loc_pt = Point {
            x: geometry.universe_x(encounter.log_x),
            y: geometry.universe_y(encounter.log_y),
        };
        let radius = encounter.radius.wrapping_add(100);
        let dx = encounter
            .loc_pt
            .x
            .wrapping_sub(encounter.origin.x)
            .wrapping_abs() as u16;
        let dy = encounter
            .loc_pt
            .y
            .wrapping_sub(encounter.origin.y)
            .wrapping_abs() as u16;
        if dx >= radius
            || dy >= radius
            || dx as u32 * dx as u32 + dy as u32 * dy as u32 >= radius as u32 * radius as u32
        {
            cx.element_mut(element).flags |= NONSOLID;
            cx.element_mut(element).life = 0;
            if encounter.transition_state == 0 {
                cx.element_mut(element).death = Some(ElementHook::new(
                    "navigation::hyper_encounters::transition",
                    transition,
                ));
                encounter.transition_state = -1;
                cx.element_mut(element).hits = 1;
            } else {
                cx.element_mut(element).death = None;
                return false;
            }
        }
    }
    let point = encounter.loc_pt;
    let dx = point.x as i32 - universe.x as i32;
    let dy = point.y as i32 - universe.y as i32;
    if (-63..=63).contains(&dx) && (-50..=50).contains(&dy) {
        cx.element_mut(element).next.location = Point {
            x: ((encounter.log_x - cx.world.data.flagship.log_x) as i16 as i32
                + (geometry.width() >> 1)) as i16,
            y: ((encounter.log_y - cx.world.data.flagship.log_y) as i16 as i32
                + (geometry.height() >> 1)) as i16,
        };
        if cx.element_mut(element).flags & NONSOLID != 0 && encounter.transition_state == 0 {
            let next = cx.element(element).next.location;
            cx.element_mut(element).current.location = next;
            cx.primitive_style_mut(element).kind = STAMP_PRIMITIVE;
            if cx.element_mut(element).death.is_none() {
                cx.init_intersect_start(element);
                cx.element_mut(element).flags &= !NONSOLID;
            }
        }
    } else {
        cx.element_mut(element).flags |= NONSOLID;
        if dx < -(XOFFS as i32) || dx > XOFFS as i32 || dy < -(YOFFS as i32) || dy > YOFFS as i32 {
            cx.element_mut(element).life = 0;
            cx.element_mut(element).death = None;
            return false;
        }
        cx.primitive_style_mut(element).kind = EMPTY_PRIMITIVE;
    }
    *stamp = Point {
        x: ((point.x as i32 * 56 / (63 * 12)) as i16).wrapping_sub(ox),
        y: (((9999 - point.y as i32) * 53 / (50 * 12)) as i16).wrapping_sub(oy),
    };
    true
}
pub(super) fn process_all(cx: &mut Cx<'_>, universe: Point, ox: i16, oy: i16) {
    let frame = cx.absolute_frame(
        Frame::retain(&cx.kernel.renderer, cx.kernel.stars_in_space).view(),
        91,
    );
    let radar = uqm_engine::battle::hyperspace::radar_context(cx.kernel);
    let mut stamp = Point { x: 0, y: 0 };
    let mut next = cx.world.encounters_ref().head();
    while let Some(id) = next {
        let encounters = cx.world.encounters_ref();
        let mut encounter = *encounters.get(id);
        next = encounters.succ(id);
        if process(cx, &mut encounter, universe, ox, oy, &mut stamp) {
            radar.draw_stamp(
                &uqm_engine::graphics::drawable::ContextFrame::retain(
                    &cx.kernel.renderer,
                    frame.raw(),
                ),
                stamp,
            );
            *cx.world.encounters().get_mut(id) = encounter;
        } else {
            cx.world.encounters().remove(id);
            cx.world.encounters().free(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{battle::Battle, Game};

    #[test]
    fn wrapping_keeps_both_edges_and_single_screen_displacement() {
        assert_eq!(wrap(-1, 8192), 8191);
        assert_eq!(wrap(8192, 8192), 0);
        assert_eq!(wrap(0, 8192), 0);
        assert_eq!(wrap(8191, 8192), 8191);
    }

    #[test]
    fn reforming_one_shots_and_quasispace_do_not_allocate_or_draw_rng() {
        let mut game = Game::new();
        game.world.story = Some(uqm_engine::world::story::StoryState::new());
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        let mut encounter = uqm_engine::world::queues::EncounterRecord {
            flags: (ENCOUNTER_REFORMING | ONE_SHOT_ENCOUNTER),
            num_ships: 1,
            ..Default::default()
        };
        assert!(add(&mut cx, &mut encounter, Point { x: 100, y: 100 }).is_none());
        assert_eq!(encounter.transition_state, 100);
        assert_eq!(encounter.flags, ONE_SHOT_ENCOUNTER);
        cx.world.set_story_state(StoryKey::ARILOU_SPACE_SIDE, 3);
        encounter.flags = ENCOUNTER_REFORMING;
        encounter.transition_state = 9;
        assert!(add(&mut cx, &mut encounter, Point { x: 100, y: 100 }).is_none());
        assert_eq!(encounter.transition_state, 9);
        assert_eq!(encounter.flags, ENCOUNTER_REFORMING);
        assert_eq!(cx.world.random.seed(), rng_before, "unexpected RNG draw");
    }
}
