//! Hyperspace radar, nearby star and portal elements.
use super::hyper_encounters::{allocate, ambient, process_all, XOFFS, YOFFS};
use super::hyper_transition::{portal_collision, portal_death, star_collision, star_death};
use super::hyper_units::{Geometry, ARILOU_HOME_X, ARILOU_HOME_Y};
use super::{color, get};
use crate::planets::generate::consts::{NUM_STAR_COLORS, SUPER_GIANT_STAR};
use crate::planets::starmap::find_star_id;
use uqm_engine::battle::views::FrameSelection as Frame;
use uqm_engine::battle::{CollisionHook, ElementHook};
use uqm_engine::graphics::{
    context::ContextLease, drawable::ContextFrame, geometry::Extent, geometry::Point,
    geometry::Rect,
};
use uqm_engine::{
    battle::{hyperspace as resources, Cx},
    StoryKey,
};

fn grid(context: &ContextLease, ux: i16, uy: i16, ox: i16, oy: i16) {
    context.clear();
    let sx = (ux as i32 - 378).max(0) / 200 * 200;
    let ex = (ux as i32 + 378).min(10000);
    let sy = (uy as i32 - 300).max(0) / 200 * 200;
    let ey = (uy as i32 + 300).min(10000);
    let mut rect = Rect {
        corner: Point {
            x: 0,
            y: (((9999 - ey) * 53 / 600) as i16).wrapping_sub(oy),
        },
        extent: Extent {
            width: 1,
            height: 0,
        },
    };
    rect.extent.height = (((9999 - sy) * 53 / 600) as i16)
        .wrapping_sub(oy)
        .wrapping_sub(rect.corner.y)
        .wrapping_add(1);
    for x in (sx..=ex).step_by(200) {
        rect.corner.x = ((x * 56 / 756) as i16).wrapping_sub(ox);
        context.fill_rectangle(color(0, 16, 0), rect);
    }
    rect.corner.x = ((sx * 56 / 756) as i16).wrapping_sub(ox);
    rect.extent.width = ((ex * 56 / 756) as i16)
        .wrapping_sub(ox)
        .wrapping_sub(rect.corner.x)
        .wrapping_add(1);
    rect.extent.height = 1;
    for y in (sy..=ey).step_by(200) {
        rect.corner.y = (((9999 - y) * 53 / 600) as i16).wrapping_sub(oy);
        context.fill_rectangle(color(0, 16, 0), rect);
    }
}
fn radar(point: Point, ox: i16, oy: i16) -> Point {
    Point {
        x: ((point.x as i32 * 56 / 756) as i16).wrapping_sub(ox),
        y: (((9999 - point.y as i32) * 53 / 600) as i16).wrapping_sub(oy),
    }
}

pub fn seed_universe(
    cx: &mut Cx<'_>,
    catalog: &[uqm_engine::world::CStarDesc; uqm_engine::world::CATALOG_LEN],
) -> Option<Point> {
    let geometry = Geometry::new(cx.screen_dimensions());
    let universe = Point {
        x: geometry.universe_x(cx.world.data.flagship.log_x),
        y: geometry.universe_y(cx.world.data.flagship.log_y),
    };
    let stars = Frame::retain(&cx.kernel.renderer, cx.kernel.stars_in_space);
    let blip = cx.absolute_frame(stars.view(), 90);
    let context = resources::radar_context(cx.kernel);
    context.with_batch(|| {
        let ox = (universe.x as i32 * 56 / 756 - 28) as i16;
        let oy = ((9999 - universe.y as i32) * 53 / 600 - 26) as i16;
        let side = get(cx.world, StoryKey::ARILOU_SPACE_SIDE);
        grid(&context, universe.x, universe.y, ox, oy);
        let mut last = None;
        while let Some(star) = find_star_id(cx.world, catalog, last, universe, XOFFS, YOFFS) {
            last = Some(star);
            let point = catalog[star.0].star_pt;
            let mut kind = (catalog[star.0].star_type >> 3) & 3;
            if side >= 2 && point.x == ARILOU_HOME_X as i16 && point.y == ARILOU_HOME_Y as i16 {
                kind = SUPER_GIANT_STAR;
            }
            draw(
                &context,
                cx.relative_frame(blip.view(), kind as i16 + 2),
                radar(point, ox, oy),
            );
        }
        let (portals, count) = super::portal::portals(cx.world, cx.kernel, universe);
        if count != 0 {
            for i in (0..count).rev() {
                let (point, index) = portals[i];
                let sx = point.x.wrapping_sub(universe.x).wrapping_add(XOFFS);
                let sy = point.y.wrapping_sub(universe.y).wrapping_add(YOFFS);
                if sx < 0 || sy < 0 || sx >= XOFFS * 2 || sy >= YOFFS * 2 {
                    continue;
                }
                draw(
                    &context,
                    cx.absolute_frame(stars.view(), 95),
                    radar(point, ox, oy),
                );
                if (point.x as i32 - universe.x as i32).abs() > XOFFS as i32 / 12
                    || (point.y as i32 - universe.y as i32).abs() > YOFFS as i32 / 12
                {
                    continue;
                }
                let Some(element) = allocate(cx, point) else {
                    continue;
                };
                cx.set_frame(
                    element,
                    false,
                    cx.absolute_frame(
                        Frame::retain(
                            &cx.kernel.renderer,
                            cx.kernel.hyperstars
                                [1 + (get(cx.world, StoryKey::ARILOU_SPACE_SIDE) >> 1) as usize],
                        )
                        .view(),
                        index,
                    ),
                );
                cx.element_mut(element).pre = None;
                cx.element_mut(element).post = None;
                cx.element_mut(element).collide = Some(CollisionHook::new(
                    "navigation::hyper_transition::portal_collision",
                    portal_collision,
                ));
                cx.setup_element(element);
                if side == 1 || side == 2 {
                    cx.element_mut(element).death = Some(ElementHook::new(
                        "navigation::hyper_transition::portal_death",
                        portal_death,
                    ));
                } else {
                    cx.element_mut(element).death = None;
                    cx.set_intersect_frame(element, cx.retreat_frame(stars.view()));
                }
                let head = cx.elements().head();
                cx.insert_before(element, head);
            }
        }
        let mut last = None;
        while let Some(star) = find_star_id(cx.world, catalog, last, universe, XOFFS, YOFFS) {
            last = Some(star);
            let point = catalog[star.0].star_pt;
            if (point.x as i32 - universe.x as i32).abs() > XOFFS as i32 / 12
                || (point.y as i32 - universe.y as i32).abs() > YOFFS as i32 / 12
            {
                continue;
            }
            let Some(element) = allocate(cx, point) else {
                continue;
            };
            let kind = catalog[star.0].star_type;
            cx.set_frame(
                element,
                false,
                cx.absolute_frame(
                    Frame::retain(
                        &cx.kernel.renderer,
                        cx.kernel.hyperstars
                            [1 + (get(cx.world, StoryKey::ARILOU_SPACE_SIDE) >> 1) as usize],
                    )
                    .view(),
                    (((kind >> 3) & 3) as u16 * u16::from(NUM_STAR_COLORS)) + (kind >> 5) as u16,
                ),
            );
            cx.element_mut(element).pre = None;
            cx.element_mut(element).post = None;
            cx.element_mut(element).collide = Some(CollisionHook::new(
                "navigation::hyper_transition::star_collision",
                star_collision,
            ));
            cx.setup_element(element);
            if Some(star) == cx.world.current_star && get(cx.world, StoryKey::PORTAL_COUNTER) == 0 {
                cx.element_mut(element).death = Some(ElementHook::new(
                    "navigation::hyper_transition::star_death",
                    star_death,
                ));
            } else {
                cx.element_mut(element).death = None;
                cx.set_intersect_frame(element, cx.retreat_frame(stars.view()));
            }
            let head = cx.elements().head();
            cx.insert_before(element, head);
        }
        process_all(cx, universe, ox, oy);
        draw(&context, blip, Point { x: 28, y: 26 });
        let mut rect = Rect {
            corner: Point { x: 0, y: 0 },
            extent: Extent {
                width: 55,
                height: 1,
            },
        };
        context.fill_rectangle(color(14, 14, 14), rect);
        rect.extent = Extent {
            width: 1,
            height: 52,
        };
        context.fill_rectangle(color(14, 14, 14), rect);
        rect.corner = Point { x: 55, y: 1 };
        context.fill_rectangle(color(6, 6, 6), rect);
        rect.corner = Point { x: 1, y: 52 };
        rect.extent = Extent {
            width: 54,
            height: 1,
        };
        context.fill_rectangle(color(6, 6, 6), rect);
        rect.corner.x = 0;
        context.draw_point(color(8, 8, 8), rect.corner);
        rect.corner = Point { x: 55, y: 0 };
        context.draw_point(color(8, 8, 8), rect.corner);
    });
    if cx.random() as u16 & 7 == 0 {
        ambient(cx);
    }
    if universe.x != cx.world.data.game.ship_stamp.origin.x
        || universe.y != cx.world.data.game.ship_stamp.origin.y
    {
        cx.world.data.game.ship_stamp.origin = universe;
        Some(universe)
    } else {
        None
    }
}

fn draw(context: &ContextLease, frame: Frame, origin: Point) {
    context.draw_stamp(
        &ContextFrame::retain(context.renderer(), frame.raw()),
        origin,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radar_projection_centers_ship_and_preserves_axis_scaling() {
        for point in [
            Point { x: 0, y: 0 },
            Point { x: 1752, y: 1450 },
            Point { x: 9999, y: 9999 },
        ] {
            let ox = (point.x as i32 * 56 / 756 - 28) as i16;
            let oy = ((9999 - point.y as i32) * 53 / 600 - 26) as i16;
            let center = radar(point, ox, oy);
            assert_eq!((center.x, center.y), (28, 26));
        }
        let point = radar(Point { x: 756, y: 9399 }, 0, 0);
        assert_eq!((point.x, point.y), (56, 53));
    }
}
