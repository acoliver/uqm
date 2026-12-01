//! Live element, collision traversal, camera and display-list processing.
//! Integer narrowing follows `uqm/process.c` and its header macros.

use crate::battle::galaxy::move_galaxy;
use crate::starbase::ids::STATUS_WIDTH;
use uqm_engine::battle::ai_constants::IGNORE_SIMILAR;
use uqm_engine::battle::flags::{
    APPEARING, CHANGING, COLLISION, DEFY_PHYSICS, DISAPPEARING, FINITE_LIFE, IGNORE_VELOCITY,
    IN_LAST_BATTLE, MAX_TIME_VALUE, NONSOLID, NORMAL_LIFE, PLAYER_SHIP, POST_PROCESS, PRE_PROCESS,
    SHIP_AT_MAX_SPEED, SHIP_BEYOND_MAX_SPEED, STAMPFILL_PRIMITIVE,
};
use uqm_engine::battle::LINE_PRIMITIVE;
use uqm_engine::battle::{EMPTY_PRIMITIVE, STAMP_PRIMITIVE};
use uqm_engine::graphics::geometry::Line;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::math::battle_types::{
    MAX_REDUCTION, MAX_VIS_REDUCTION, MAX_ZOOM_OUT, ONE_SHIFT, REDUCTION_SHIFT, ZOOM_SHIFT,
};
use uqm_engine::math::wrap_delta;
use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, CHECK_LOAD};
use uqm_engine::world::activity::activity_kinds::{IN_ENCOUNTER, SUPER_MELEE};
use uqm_engine::world::IN_HYPERSPACE;
const GSCALE_IDENTITY: u32 = 256;
const VIEW_STATE_VIEW_CHANGE: u32 = 2;
const VIEW_STATE_VIEW_SCROLL: u32 = 1;
const VIEW_STATE_VIEW_STABLE: u32 = 0;

mod collision_motion;
pub mod dispatch;
pub mod invoke_collision;
pub mod invoke_element;
mod queue_view;

const SKIP_COLLISION: u16 = NONSOLID as u16 | DISAPPEARING as u16;
const COLLISION_BIT: u16 = COLLISION as u16;
const PRE_PROCESS_BIT: u16 = PRE_PROCESS as u16;
const POST_PROCESS_BIT: u16 = POST_PROCESS as u16;
const CHANGE_BITS: u16 = APPEARING as u16 | CHANGING as u16;
const SCALE_STEP: i32 = 0;
const SCALE_TRILINEAR: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum ViewState {
    Stable = VIEW_STATE_VIEW_STABLE,
    Scroll = VIEW_STATE_VIEW_SCROLL,
    Change = VIEW_STATE_VIEW_CHANGE,
}

use queue_view::draw_frame;

fn display_align(value: i32) -> i16 {
    (value as i16) & !((1 << ONE_SHIFT) - 1)
}

fn wrap_value(value: i32, extent: i32) -> i16 {
    (if value < 0 {
        value + extent
    } else if value >= extent {
        value - extent
    } else {
        value
    } as u16) as i16
}

fn calc_zoom_stuff(zoom: i16) -> (u16, u16) {
    let index = if i32::from(zoom) < 2 << ZOOM_SHIFT {
        0
    } else if i32::from(zoom) < 4 << ZOOM_SHIFT {
        1
    } else {
        2
    };
    (
        index,
        ((1 << (u32::from(index) + ZOOM_SHIFT + 8)) / i32::from(zoom)) as u16,
    )
}

fn calc_reduction(
    mut dx: i16,
    mut dy: i16,
    zoom: i16,
    step: bool,
    activity: u8,
    width: i32,
    height: i32,
) -> u16 {
    if activity > IN_ENCOUNTER as u8 {
        return if step { 0 } else { 1 << ZOOM_SHIFT };
    }
    if step {
        let (sdx, sdy) = (dx, dy);
        let mut reduction = MAX_VIS_REDUCTION as u16;
        // Each compound assignment narrows to SIZE before the comparison.
        while {
            dx = (i32::from(dx) << REDUCTION_SHIFT) as i16;
            i32::from(dx) <= width >> (MAX_REDUCTION - MAX_VIS_REDUCTION)
        } && {
            dy = (i32::from(dy) << REDUCTION_SHIFT) as i16;
            i32::from(dy) <= height >> (MAX_REDUCTION - MAX_VIS_REDUCTION)
        } && reduction > 0
        {
            reduction = reduction.wrapping_sub(REDUCTION_SHIFT as u16);
        }
        if i32::from(reduction) < i32::from(zoom) && i32::from(zoom) <= MAX_VIS_REDUCTION as i32 {
            let shift = MAX_VIS_REDUCTION - u32::from(reduction);
            if ((i32::from(sdx) + (24 << ONE_SHIFT)) << shift)
                > width >> (MAX_REDUCTION - MAX_VIS_REDUCTION)
                || ((i32::from(sdy) + (20 << ONE_SHIFT)) << shift)
                    > height >> (MAX_REDUCTION - MAX_VIS_REDUCTION)
            {
                reduction = reduction.wrapping_add(REDUCTION_SHIFT as u16);
            }
        }
        if reduction == 0 && activity == IN_LAST_BATTLE as u8 {
            reduction = reduction.wrapping_add(REDUCTION_SHIFT as u16);
        }
        reduction
    } else {
        dx = (i32::from(dx) * MAX_ZOOM_OUT as i32 / (width >> 2)) as i16;
        dx = dx.clamp(1 << ZOOM_SHIFT, MAX_ZOOM_OUT as i16);
        dy = (i32::from(dy) * MAX_ZOOM_OUT as i32 / (height >> 2)) as i16;
        dy = dy.clamp(1 << ZOOM_SHIFT, MAX_ZOOM_OUT as i16);
        let mut reduction = dx.max(dy) as u16;
        if reduction < 2 << ZOOM_SHIFT && activity == IN_LAST_BATTLE as u8 {
            reduction = 2 << ZOOM_SHIFT;
        }
        reduction
    }
}

fn view_scroll(origin: Point, ships_alive: u16, width: i32, height: i32) -> (i16, i16) {
    let mut dx = wrap_delta(
        i32::from((width >> 1) as i16).wrapping_sub(i32::from(origin.x)) as i16,
        width,
    );
    let mut dy = wrap_delta(
        i32::from((height >> 1) as i16).wrapping_sub(i32::from(origin.y)) as i16,
        height,
    );
    if ships_alive == 1 {
        let jump_x = display_align(width / 75);
        let jump_y = display_align(height / 75);
        dx = dx.clamp(-jump_x, jump_x);
        dy = dy.clamp(-jump_y, jump_y);
    }
    (dx, dy)
}

fn view_origin(
    zoom: i16,
    mut reduction: i16,
    ships_alive: u16,
    step: bool,
    width: i32,
    height: i32,
) -> (Point, i16) {
    let (x, y) = if step {
        (
            i32::from((width >> 1) as i16)
                - (width >> (MAX_REDUCTION as i32 + 1 - i32::from(reduction))),
            i32::from((height >> 1) as i16)
                - (height >> (MAX_REDUCTION as i32 + 1 - i32::from(reduction))),
        )
    } else {
        let jump = (1 << ZOOM_SHIFT) >> 3;
        if ships_alive == 1
            && zoom > reduction
            && i32::from(zoom) <= MAX_ZOOM_OUT as i32
            && i32::from(zoom) - i32::from(reduction) > jump
        {
            reduction = (i32::from(zoom) - jump) as i16;
        }
        (
            i32::from(display_align(
                (width >> 1) - width * i32::from(reduction) / ((MAX_ZOOM_OUT as i32) << 2),
            )),
            i32::from(display_align(
                (height >> 1) - height * i32::from(reduction) / ((MAX_ZOOM_OUT as i32) << 2),
            )),
        )
    };
    (
        Point {
            x: x as i16,
            y: y as i16,
        },
        reduction,
    )
}

fn collision_eligible(af: u16, bf: u16, same_parent: bool, a_mass: u8, b_mass: u8) -> bool {
    af & SKIP_COLLISION == 0
        && (bf & af) & COLLISION_BIT == 0
        && ((bf & af) & IGNORE_SIMILAR as u16 == 0 || !same_parent)
        && (b_mass != 0 || a_mass != 0)
}

fn calc_display_coord(c: i16, origin: i16, reduction: i16, step: bool) -> i16 {
    let delta = i32::from(c) - i32::from(origin);
    (if step {
        delta >> reduction
    } else {
        (delta << ZOOM_SHIFT) / i32::from(reduction)
    }) as i16
}

use helpers::*;
mod helpers {
    use super::*;
    pub(super) fn width(pixels: i32) -> i32 {
        (pixels - STATUS_WIDTH) << (ONE_SHIFT + MAX_REDUCTION)
    }
    pub(super) fn height(pixels: i32) -> i32 {
        pixels << (ONE_SHIFT + MAX_REDUCTION)
    }

    pub(super) fn colliding(flags: u16) -> bool {
        flags & SKIP_COLLISION == 0
    }
}

pub mod engine {
    use super::invoke_element::invoke_element;
    use super::*;
    use uqm_engine::battle::{Cx, ElementId};

    fn damage(cx: &mut Cx<'_>, id: ElementId) {
        let amount = cx.element(id).hits as i16;
        cx.damage(id, amount);
    }

    fn preprocess(cx: &mut Cx<'_>, e: ElementId) {
        if cx.elements()[e].state.life == 0 {
            if cx.elements()[e].parent != uqm_engine::battle::Parent::None {
                cx.untarget(e);
            }
            cx.element_mut(e).flags |= DISAPPEARING as u16;
            if let Some(death) = cx.elements()[e].state.death {
                invoke_element(cx, death, e);
            }
        }
        let mut flags = cx.elements()[e].state.flags;
        if flags & DISAPPEARING as u16 == 0 {
            if flags & APPEARING as u16 != 0 {
                cx.copy_current_to_next(e);
                if colliding(cx.element(e).flags) {
                    cx.init_intersect_start(e);
                    cx.init_intersect_end(e);
                    cx.refresh_intersect_frame(e);
                }
                if flags & PLAYER_SHIP as u16 != 0 {
                    flags &= !(APPEARING as u16);
                }
            }
            if let Some(pre) = cx.elements()[e].state.pre {
                if flags & APPEARING as u16 == 0 {
                    invoke_element(cx, pre, e);
                    flags = cx.elements()[e].state.flags;
                    if flags & CHANGING as u16 != 0 && colliding(cx.element(e).flags) {
                        cx.refresh_intersect_frame(e);
                    }
                }
            }
            if flags & IGNORE_VELOCITY as u16 == 0 {
                let (velocity_x, velocity_y) = (cx.element_mut(e).velocity).get_next_components(1);
                let (dx, dy) = (velocity_x as i16, velocity_y as i16);
                if dx != 0 || dy != 0 {
                    flags |= CHANGING as u16;
                    cx.element_mut(e).next.location.x =
                        cx.elements()[e].state.next.location.x.wrapping_add(dx);
                    cx.element_mut(e).next.location.y =
                        cx.elements()[e].state.next.location.y.wrapping_add(dy);
                }
            }
            if colliding(cx.element(e).flags) {
                cx.init_intersect_end(e);
            }
            if flags & FINITE_LIFE as u16 != 0 {
                cx.element_mut(e).life = cx.elements()[e].state.life.wrapping_sub(1);
            }
        }
        cx.element_mut(e).flags =
            (flags & !((POST_PROCESS | COLLISION) as u16)) | PRE_PROCESS as u16;
    }
    fn collide_native(cx: &mut Cx<'_>, a: ElementId, b: ElementId) {
        let mut left = cx.element(a);
        let mut right = cx.element(b);
        let masses = [left.mass, right.mass];
        let locations = [
            (left.current.location, left.next.location),
            (right.current.location, right.next.location),
        ];
        let (scalar, angles) = collision_motion::impulse(
            &mut collision_motion::Motion {
                flags: &mut left.flags,
                velocity: &mut left.velocity,
            },
            &mut collision_motion::Motion {
                flags: &mut right.flags,
                velocity: &mut right.velocity,
            },
            locations,
            masses,
        );
        cx.element_mut(a).flags = left.flags;
        cx.element_mut(a).velocity = left.velocity;
        cx.element_mut(b).flags = right.flags;
        cx.element_mut(b).velocity = right.velocity;
        let total = i16::from(masses[0]) + i16::from(masses[1]);
        for (e, mass, angle) in [(a, masses[0], angles[0]), (b, masses[1], angles[1])] {
            if !collision_motion::movable(mass) {
                continue;
            }
            if cx.element(e).flags & PLAYER_SHIP as u16 != 0 {
                let ship = cx.owner(e);
                cx.ship_state_mut(ship).status &=
                    !((SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16);
            }
            let mut state = cx.element(e);
            let mut waits = (state.turn, state.thrust);
            collision_motion::respond(
                &mut collision_motion::Motion {
                    flags: &mut state.flags,
                    velocity: &mut state.velocity,
                },
                mass,
                total,
                angle,
                scalar,
                &mut waits,
            );
            cx.element_mut(e).flags = state.flags;
            cx.element_mut(e).velocity = state.velocity;
            cx.element_mut(e).turn = waits.0;
            cx.element_mut(e).thrust = waits.1;
        }
    }

    /// # Safety
    /// Elements must belong to the initialized display queue on the game thread,
    /// with live collision images and callbacks on every solid element.
    fn align_contact_frame(
        cx: &mut Cx<'_>,
        id: ElementId,
        current: &uqm_engine::battle::frames::FrameSelection,
        next: &uqm_engine::battle::frames::FrameSelection,
    ) {
        if cx.frame_number(current.view()) != cx.frame_number(next.view()) {
            cx.set_frame(id, true, cx.equivalent_frame(next.view(), current.view()));
        } else if next != current {
            cx.copy_current_image_to_next(id);
            if cx.element(id).life > NORMAL_LIFE as u16 {
                cx.element_mut(id).life = NORMAL_LIFE as u16;
            }
        }
    }

    /// Whether contact search left an element in a collision this frame.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Contact {
        Clear,
        Collided,
    }

    impl Contact {
        fn of(flags: u16) -> Self {
            if flags & COLLISION_BIT != 0 {
                Self::Collided
            } else {
                Self::Clear
            }
        }
    }

    pub fn process_collisions(
        cx: &mut Cx<'_>,
        mut next_test: Option<ElementId>,
        el: ElementId,
        min_time: u16,
        process_flags: u16,
    ) -> Contact {
        while let Some(test) = next_test {
            if cx.elements()[test].state.flags & process_flags == 0 {
                preprocess(cx, test);
            }
            // A death callback can retire every element owned by its ship,
            // including the active projectile, and clear their callbacks.
            if !colliding(cx.element(el).flags) {
                cx.element_mut(el).flags |= COLLISION as u16;
                return Contact::Collided;
            }
            next_test = cx.elements().succ(test);
            if test == el {
                continue;
            }
            if collision_eligible(
                cx.elements()[test].state.flags,
                cx.elements()[el].state.flags,
                cx.elements()[test].parent == cx.elements()[el].parent,
                cx.elements()[test].state.mass,
                cx.elements()[el].state.mass,
            ) {
                let mut state_flags = cx.elements()[el].state.flags;
                let mut test_state_flags = cx.elements()[test].state.flags;
                let finite_life = FINITE_LIFE as u16;
                let mut time_value;
                if (state_flags | test_state_flags) & finite_life != 0
                    && (((state_flags & APPEARING as u16 != 0) && cx.elements()[el].state.life > 1)
                        || ((test_state_flags & APPEARING as u16 != 0)
                            && cx.elements()[test].state.life > 1))
                {
                    time_value = 0;
                } else {
                    loop {
                        time_value = cx.intersect_elements(el, test, min_time);
                        if time_value != 1 || (state_flags | test_state_flags) & finite_life != 0 {
                            break;
                        }
                        if state_flags & COLLISION_BIT != 0 {
                            cx.init_intersect_end(test);
                            cx.set_intersect_origin(
                                test,
                                cx.elements()[test].intersect_control.end_point,
                            );
                            time_value = cx.intersect_elements(el, test, 1);
                            cx.init_intersect_start(test);
                        }
                        if time_value == 1 {
                            let cur = cx.elements()[el].state.current.image.frame.clone();
                            let next = cx.elements()[el].state.next.image.frame.clone();
                            let tcur = cx.elements()[test].state.current.image.frame.clone();
                            let tnext = cx.elements()[test].state.next.image.frame.clone();
                            if next == cur && tnext == tcur {
                                if test_state_flags & APPEARING as u16 != 0 {
                                    damage(cx, test);
                                    if cx.elements()[test].parent
                                        != uqm_engine::battle::Parent::None
                                    {
                                        cx.untarget(test);
                                    }
                                    cx.element_mut(test).flags |= (COLLISION | DISAPPEARING) as u16;
                                    if let Some(death) = cx.elements()[test].state.death {
                                        invoke_element(cx, death, test);
                                    }
                                }
                                if state_flags & APPEARING as u16 != 0 {
                                    damage(cx, el);
                                    if cx.elements()[el].parent != uqm_engine::battle::Parent::None
                                    {
                                        cx.untarget(el);
                                    }
                                    cx.element_mut(el).flags |= (COLLISION | DISAPPEARING) as u16;
                                    if let Some(death) = cx.elements()[el].state.death {
                                        invoke_element(cx, death, el);
                                    }
                                    return Contact::Collided;
                                }
                                time_value = 0;
                            } else {
                                align_contact_frame(cx, el, &cur, &next);
                                align_contact_frame(cx, test, &tcur, &tnext);
                                cx.init_intersect_start(el);
                                cx.init_intersect_end(el);
                                cx.refresh_intersect_frame(el);
                                if state_flags & PLAYER_SHIP as u16 != 0 {
                                    let owner = cx.owner(el);
                                    let frame = &cx.elements()[el].state.next.image.frame;
                                    cx.ship_state_mut(owner).facing = cx.frame_number(frame.view());
                                }
                                cx.init_intersect_start(test);
                                cx.init_intersect_end(test);
                                cx.refresh_intersect_frame(test);
                                if test_state_flags & PLAYER_SHIP as u16 != 0 {
                                    let owner = cx.owner(test);
                                    let frame = &cx.elements()[test].state.next.image.frame;
                                    cx.ship_state_mut(owner).facing = cx.frame_number(frame.view());
                                }
                            }
                        }
                        if time_value == 0 {
                            cx.init_intersect_end(el);
                            cx.init_intersect_end(test);
                            break;
                        }
                    }
                }
                if time_value > 0 {
                    let mut save = cx.elements()[el].intersect_control.end_point;
                    let mut test_save = cx.elements()[test].intersect_control.end_point;
                    cx.init_intersect_end(el);
                    cx.init_intersect_end(test);
                    let collided = time_value == 1
                        || ((state_flags & COLLISION_BIT != 0
                            || process_collisions(
                                cx,
                                next_test,
                                el,
                                time_value - 1,
                                process_flags,
                            ) == Contact::Clear)
                            && (test_state_flags & COLLISION_BIT != 0
                                || process_collisions(
                                    cx,
                                    if cx.elements()[test].state.flags & APPEARING as u16 == 0 {
                                        cx.elements().succ(el)
                                    } else {
                                        cx.elements().head()
                                    },
                                    test,
                                    time_value - 1,
                                    process_flags,
                                ) == Contact::Clear));
                    if collided {
                        state_flags = cx.elements()[el].state.flags;
                        test_state_flags = cx.elements()[test].state.flags;
                        super::invoke_collision::invoke_pair(
                            cx,
                            el,
                            &mut save,
                            test,
                            &mut test_save,
                            test_state_flags & PLAYER_SHIP as u16 != 0,
                        );
                        if cx.elements()[test].state.flags & COLLISION_BIT != 0
                            && test_state_flags & COLLISION_BIT == 0
                        {
                            cx.set_intersect_origin(test, test_save);
                            cx.element_mut(test).next.location.x = test_save.x << ONE_SHIFT;
                            cx.element_mut(test).next.location.y = test_save.y << ONE_SHIFT;
                            cx.init_intersect_end(test);
                        }
                        if cx.elements()[el].state.flags & COLLISION_BIT != 0 {
                            if state_flags & COLLISION_BIT == 0 {
                                cx.set_intersect_origin(el, save);
                                cx.element_mut(el).next.location.x = save.x << ONE_SHIFT;
                                cx.element_mut(el).next.location.y = save.y << ONE_SHIFT;
                                cx.init_intersect_end(el);
                                if state_flags & finite_life == 0
                                    && test_state_flags & finite_life == 0
                                {
                                    collide_native(cx, el, test);
                                    process_collisions(
                                        cx,
                                        cx.elements().head(),
                                        el,
                                        MAX_TIME_VALUE as u16,
                                        process_flags,
                                    );
                                    process_collisions(
                                        cx,
                                        cx.elements().head(),
                                        test,
                                        MAX_TIME_VALUE as u16,
                                        process_flags,
                                    );
                                }
                            }
                            return Contact::Collided;
                        }
                        if !colliding(cx.element(el).flags) {
                            cx.element_mut(el).flags |= COLLISION_BIT;
                            return Contact::Collided;
                        }
                    }
                }
            }
        }
        Contact::of(cx.elements()[el].state.flags)
    }

    fn view_dimensions(cx: &Cx<'_>) -> (i32, i32) {
        let (w, h) = cx.screen_dimensions();
        (width(w), height(h))
    }

    fn preprocess_queue(cx: &mut Cx<'_>, scale: i32) -> (queue_view::CameraBounds, i16) {
        let active_sides = u16::from(cx.b.counters[0] != 0) + u16::from(cx.b.counters[1] != 0);
        let mut bounds = queue_view::CameraBounds::new(scale == SCALE_STEP, view_dimensions(cx));
        let mut handle = cx.elements().head();
        while let Some(e) = handle {
            if cx.elements()[e].state.flags & PRE_PROCESS_BIT == 0 {
                preprocess(cx, e);
            }
            let next = cx.elements().succ(e);
            if colliding(cx.element(e).flags) && cx.elements()[e].state.flags & COLLISION_BIT == 0 {
                process_collisions(cx, next, e, MAX_TIME_VALUE as u16, PRE_PROCESS_BIT);
            }
            if cx.elements()[e].state.flags & PLAYER_SHIP as u16 != 0 {
                bounds.include(
                    cx.elements()[e].state.next.location,
                    cx.elements()[e].state.player,
                    active_sides,
                    &queue_view::ViewConfig {
                        limit: cx.b.max_zoom_out,
                        zoom: cx.b.zoom_out,
                        step: scale == SCALE_STEP,
                        activity: cx.world.activity() as u8,
                        dimensions: view_dimensions(cx),
                    },
                );
            }
            handle = next;
        }
        let minimum = bounds.finish(cx.b.max_zoom_out, cx.b.zoom_out, scale == SCALE_STEP);
        (bounds, minimum)
    }

    fn postprocess(cx: &mut Cx<'_>, e: ElementId) {
        if let Some(post) = cx.elements()[e].state.post {
            invoke_element(cx, post, e);
        }
        cx.copy_next_to_current(e);
        if colliding(cx.element(e).flags) {
            cx.init_intersect_start(e);
            cx.init_intersect_end(e);
        }
        cx.element_mut(e).flags = (cx.elements()[e].state.flags
            & !((PRE_PROCESS | CHANGING | APPEARING) as u16))
            | POST_PROCESS_BIT;
    }

    fn calc_view_engine(
        cx: &mut Cx<'_>,
        next_reduction: i16,
        scroll: (i16, i16),
        ships_alive: u16,
        scale: i32,
    ) -> ViewState {
        let (dx, dy) = scroll;
        let state = if cx.b.zoom_out == next_reduction {
            if dx == 0 && dy == 0 && !cx.world.in_hqspace() {
                ViewState::Stable
            } else {
                ViewState::Scroll
            }
        } else {
            let (w, h) = view_dimensions(cx);
            let (new_origin, reduction) = view_origin(
                cx.b.zoom_out,
                next_reduction,
                ships_alive,
                scale == SCALE_STEP,
                w,
                h,
            );
            cx.kernel.space_origin = new_origin;
            cx.b.zoom_out = reduction;
            ViewState::Change
        };
        if (cx.world.activity() as u8) <= IN_HYPERSPACE as u8 {
            move_galaxy(cx, state as u32, dx, dy, scale);
        }
        state
    }

    pub fn init_display_list(cx: &mut Cx<'_>, step_zoom: bool) {
        if step_zoom {
            cx.b.zoom_out = (MAX_VIS_REDUCTION + 1) as i16;
            cx.b.max_zoom_out = MAX_VIS_REDUCTION as i16;
        } else {
            cx.b.zoom_out = (MAX_ZOOM_OUT + (1 << ZOOM_SHIFT)) as i16;
            cx.b.max_zoom_out = MAX_ZOOM_OUT as i16;
        }
        cx.reset_elements();
        cx.reset_display();
    }

    fn retire(cx: &mut Cx<'_>, id: ElementId) {
        crate::battle::sounds::engine::unlink(cx, id);
        cx.dispose(id);
    }

    fn postprocess_queue(
        cx: &mut Cx<'_>,
        view_state: ViewState,
        mut scroll_x: i16,
        mut scroll_y: i16,
        scale_mode: i32,
    ) {
        let reduction = if scale_mode == SCALE_STEP {
            (i32::from(cx.b.zoom_out) + ONE_SHIFT as i32) as i16
        } else {
            (i32::from(cx.b.zoom_out) << ONE_SHIFT) as i16
        };
        let mut handle = cx.elements().head();
        while let Some(e) = handle {
            let mut flags = cx.elements()[e].state.flags;
            let (delta_x, delta_y, next_handle);
            if flags & PRE_PROCESS_BIT != 0 {
                if flags & COLLISION_BIT == 0 {
                    cx.element_mut(e).flags &= !(DEFY_PHYSICS as u16);
                } else {
                    cx.element_mut(e).flags &= !COLLISION_BIT;
                }
                (delta_x, delta_y) = if flags & POST_PROCESS_BIT != 0 {
                    (0, 0)
                } else {
                    (scroll_x, scroll_y)
                };
            } else {
                let mut pending = handle;
                while let Some(post) = pending {
                    if cx.elements()[post].state.flags & PRE_PROCESS_BIT == 0 {
                        preprocess(cx, post);
                    }
                    let next = cx.elements().succ(post);
                    if colliding(cx.element(post).flags)
                        && cx.elements()[post].state.flags & COLLISION_BIT == 0
                    {
                        process_collisions(
                            cx,
                            cx.elements().head(),
                            post,
                            MAX_TIME_VALUE as u16,
                            PRE_PROCESS_BIT | POST_PROCESS_BIT,
                        );
                    }
                    pending = next;
                }
                scroll_x = 0;
                scroll_y = 0;
                delta_x = 0;
                delta_y = 0;
                flags = cx.elements()[e].state.flags;
            }
            if flags & DISAPPEARING as u16 != 0 {
                next_handle = cx.elements().succ(e);
                retire(cx, e);
            } else {
                let index = cx.elements()[e].prim_index;
                let kind = cx.display_primitive(index).kind;
                if view_state != ViewState::Stable || flags & CHANGE_BITS != 0 {
                    let projection = queue_view::Projection {
                        dimensions: {
                            let (w, h) = cx.screen_dimensions();
                            (width(w), height(h))
                        },
                        origin: cx.kernel.space_origin,
                        reduction,
                        step: scale_mode == SCALE_STEP,
                    };
                    let next;
                    if kind == LINE_PRIMITIVE {
                        let (location, first, second) = projection.line(
                            cx.elements()[e].state.current.location,
                            cx.elements()[e].state.next.location,
                            (delta_x, delta_y),
                        );
                        next = location;
                        let line = Line { first, second };
                        cx.display_primitive(index).set_line(line);
                    } else {
                        next = projection
                            .scroll(cx.elements()[e].state.next.location, (delta_x, delta_y));
                        cx.display_primitive(index)
                            .set_point(projection.display(next));
                        if kind == STAMP_PRIMITIVE || kind == STAMPFILL_PRIMITIVE {
                            if view_state == ViewState::Change || flags & CHANGE_BITS != 0 {
                                let (index, scale) = if scale_mode == SCALE_STEP {
                                    (cx.b.zoom_out as u16, GSCALE_IDENTITY as u16)
                                } else {
                                    calc_zoom_stuff(cx.b.zoom_out)
                                };
                                let image = &cx.elements()[e].state.next.image;
                                let frame = cx.equivalent_frame(
                                    image.frames.view(usize::from(index)),
                                    image.frame.view(),
                                );
                                cx.set_frame(e, true, frame);
                                if scale_mode == SCALE_TRILINEAR
                                    && index < 2
                                    && scale != GSCALE_IDENTITY as u16
                                {
                                    let image = &cx.elements()[e].state.next.image;
                                    let frame = image.frame.clone();
                                    let mmframe = cx.equivalent_frame(
                                        image.frames.view(usize::from(index) + 1),
                                        frame.view(),
                                    );
                                    if !frame.is_absent() && !mmframe.is_absent() {
                                        cx.set_mipmap(frame.view(), mmframe.view());
                                    }
                                }
                            }
                            cx.project_display_stamp(e, projection.display(next));
                        }
                    }
                    cx.element_mut(e).next.location = next;
                }
                postprocess(cx, e);
                if kind < EMPTY_PRIMITIVE {
                    cx.append_display(cx.elements()[e].prim_index);
                }
                next_handle = cx.elements().succ(e);
            }
            handle = next_handle;
        }
    }

    /// Simulation phase: status queue preprocess/collisions, view advance and
    /// postprocess. Owns no drawing or context lease; callers drive drawing
    /// through `draw_queue`.
    pub fn update_queue(cx: &mut Cx<'_>) {
        use uqm_engine::battle::QueueContext;
        cx.b.queue_context = QueueContext::Status;
        let scale = cx.kernel.configuration.preferences().melee_scale;
        let (bounds, minimum) = preprocess_queue(cx, scale);
        let (w, h) = view_dimensions(cx);
        let (mut sx, mut sy) = view_scroll(bounds.origin, bounds.ships_alive, w, h);
        if (sx != 0 || sy != 0) && cx.world.in_hqspace() {
            cx.move_hyperspace(&mut sx, &mut sy);
        }
        let state = calc_view_engine(cx, minimum, (sx, sy), bounds.ships_alive, scale);
        postprocess_queue(cx, state, sx, sy, scale);
        if cx.kernel.configuration.preferences().stereo_sfx != 0 {
            crate::battle::sounds::engine::update_positions(cx);
        }
    }

    pub fn draw_queue(cx: &mut Cx<'_>, clear: bool) {
        use uqm_engine::battle::QueueContext;
        use uqm_engine::graphics::context::ContextLease;
        cx.b.queue_context = QueueContext::Space;
        let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
        let activity = cx.world.activity();
        if activity as u8 == SUPER_MELEE as u8 || activity & (CHECK_ABORT | CHECK_LOAD) == 0 {
            if draw_frame(&mut cx.b.nth_frame) {
                if clear {
                    space.clear();
                }
                let mode = cx.kernel.configuration.preferences().melee_scale;
                let scale = queue_view::render_scale(mode, cx.b.zoom_out);
                space.draw_primitives(&mut cx.display_batch(), scale);
            }
        } else {
            cx.kernel.sounds.silence();
        }
        crate::battle::sounds::engine::flush_sounds(cx);
        cx.clear_display_order();
    }

    #[cfg(test)]
    mod tick_tests;
}

pub use engine::{init_display_list, process_collisions, Contact};

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::battle::display::DisplayPool;

    #[test]
    fn frame_skip_preserves_byte_counter_cycles_and_suppression() {
        for value in 0..=u8::MAX {
            let mut unthrottled = u16::from(value);
            assert!(draw_frame(&mut unthrottled));
            assert_eq!(unthrottled, u16::from(value));
            let mut suppressed = 0xff00 | u16::from(value);
            assert!(!draw_frame(&mut suppressed));
            assert_eq!(suppressed, 0xff00 | u16::from(value));
        }
        let mut counter = 0x0303;
        for _ in 0..3 {
            assert!(!draw_frame(&mut counter));
            assert_eq!(counter, 0x0302);
            assert!(!draw_frame(&mut counter));
            assert_eq!(counter, 0x0301);
            assert!(draw_frame(&mut counter));
            assert_eq!(counter, 0x0303);
        }
        let mut borrow = 0x0100;
        assert!(!draw_frame(&mut borrow));
        assert_eq!(borrow, 0x00ff);
    }

    #[test]
    fn live_helper_dimensions_and_collision_flags() {
        assert_eq!(helpers::width(320), 8192);
        assert_eq!(helpers::height(240), 7680);
        assert!(helpers::colliding(0));
        assert!(!helpers::colliding(NONSOLID as u16));
    }

    #[test]
    fn zoom_mip_thresholds_and_integer_scale() {
        for (zoom, expected) in [
            (256, (0, 256)),
            (257, (0, 255)),
            (511, (0, 128)),
            (512, (1, 256)),
            (513, (1, 255)),
            (1023, (1, 128)),
            (1024, (2, 256)),
        ] {
            assert_eq!(calc_zoom_stuff(zoom), expected);
            assert_eq!(queue_view::render_scale(SCALE_STEP, zoom), 0);
            assert_eq!(
                queue_view::render_scale(SCALE_TRILINEAR, zoom),
                i32::from(expected.1)
            );
        }
    }

    #[test]
    fn stepped_reduction_thresholds_hysteresis_and_activity() {
        let reduction =
            |dx, dy, zoom, activity| calc_reduction(dx, dy, zoom, true, activity, 8192, 7680);
        assert_eq!(reduction(0, 0, 3, IN_ENCOUNTER as u8), 0);
        assert_eq!(reduction(1024, 960, 3, IN_ENCOUNTER as u8), 0);
        assert_eq!(reduction(1025, 0, 3, IN_ENCOUNTER as u8), 1);
        assert_eq!(reduction(2048, 1920, 3, IN_ENCOUNTER as u8), 1);
        assert_eq!(reduction(2049, 0, 3, IN_ENCOUNTER as u8), 2);
        assert_eq!(reduction(1024, 0, 1, IN_ENCOUNTER as u8), 1);
        assert_eq!(reduction(928, 880, 1, IN_ENCOUNTER as u8), 0);
        assert_eq!(reduction(929, 0, 1, IN_ENCOUNTER as u8), 1);
        assert_eq!(reduction(0, 881, 1, IN_ENCOUNTER as u8), 1);
        assert_eq!(reduction(0, 0, 3, IN_LAST_BATTLE as u8), 1);
        assert_eq!(reduction(2049, 2000, 2, IN_ENCOUNTER as u8 + 1), 0);
    }

    #[test]
    fn reduction_narrows_size_assignments_before_clamp_or_compare() {
        // The continuous quotient 65536 is narrowed to SIZE before clamping.
        assert_eq!(
            calc_reduction(32704, 0, 256, false, IN_ENCOUNTER as u8, 2044, 7680),
            256
        );
        // dx <<= 1 produces -25536, not 40000, for the first stepped comparison.
        assert_eq!(
            calc_reduction(20000, 0, 3, true, IN_ENCOUNTER as u8, 8192, 7680),
            1
        );
    }

    #[test]
    fn continuous_reduction_uses_both_axes_and_last_battle_floor() {
        let reduction = |dx, dy, activity| calc_reduction(dx, dy, 256, false, activity, 8192, 7680);
        assert_eq!(reduction(0, 0, IN_ENCOUNTER as u8), 256);
        assert_eq!(reduction(1024, 0, IN_ENCOUNTER as u8), 512);
        assert_eq!(reduction(0, 960, IN_ENCOUNTER as u8), 512);
        assert_eq!(reduction(4096, 0, IN_ENCOUNTER as u8), 1024);
        assert_eq!(reduction(0, 0, IN_LAST_BATTLE as u8), 512);
        assert_eq!(reduction(4096, 4096, IN_ENCOUNTER as u8 + 1), 256);
    }

    #[test]
    fn coordinate_wrapping_is_single_step_and_keeps_half_extent_ties() {
        assert_eq!(wrap_value(-1, 100), 99);
        assert_eq!(wrap_value(100, 100), 0);
        assert_eq!(wrap_value(201, 100), 101);
        assert_eq!(wrap_value(-201, 100), -101);
        assert_eq!(wrap_value(65535, 100), -101);
        assert_eq!(wrap_delta(-60, 100), 40);
        assert_eq!(wrap_delta(-50, 100), -50);
        assert_eq!(wrap_delta(50, 100), 50);
        assert_eq!(wrap_delta(60, 100), -40);
        assert_eq!(wrap_delta(i16::MIN, 8192), -24576);
    }

    #[test]
    fn alignment_narrows_to_coord_before_masking() {
        assert_eq!(display_align(7), 4);
        assert_eq!(display_align(-1), -4);
        assert_eq!(display_align(32769), -32768);
        assert_eq!(display_align(65539), 0);
    }

    #[test]
    fn display_coordinate_promotes_subtraction_and_narrows_only_result() {
        assert_eq!(calc_display_coord(120, 100, 2, true), 5);
        assert_eq!(calc_display_coord(120, 100, 1024, false), 5);
        assert_eq!(calc_display_coord(99, 100, 2, true), -1);
        assert_eq!(calc_display_coord(99, 100, 1024, false), 0);
        assert_eq!(calc_display_coord(32767, -32768, 2, true), 16383);
        let narrowed_endpoint = 32760i16.wrapping_add(20);
        assert_eq!(calc_display_coord(narrowed_endpoint, 0, 2, true), -8189);
    }

    #[test]
    fn camera_scroll_clamps_only_one_surviving_ship() {
        let origin = Point { x: 0, y: 0 };
        assert_eq!(view_scroll(origin, 1, 8192, 7680), (108, 100));
        assert_eq!(view_scroll(origin, 2, 8192, 7680), (4096, 3840));
        let origin = Point { x: 8191, y: 7679 };
        assert_eq!(view_scroll(origin, 1, 8192, 7680), (-108, -100));
        assert_eq!(
            view_scroll(Point { x: 4096, y: 3840 }, 0, 8192, 7680),
            (0, 0)
        );
    }

    #[test]
    fn camera_zoom_updates_stepped_zoom_and_smooths_only_one_ship_zoom_in() {
        for (reduction, x, y) in [(0, 3584, 3360), (1, 3072, 2880), (2, 2048, 1920)] {
            let (origin, zoom) = view_origin(3, reduction, 2, true, 8192, 7680);
            assert_eq!((origin.x, origin.y, zoom), (x, y, reduction));
        }
        let (origin, zoom) = view_origin(1024, 256, 1, false, 8192, 7680);
        assert_eq!((origin.x, origin.y, zoom), (2112, 1980, 992));
        let (origin, zoom) = view_origin(1024, 256, 2, false, 8192, 7680);
        assert_eq!((origin.x, origin.y, zoom), (3584, 3360, 256));
        assert_eq!(view_origin(1280, 256, 1, false, 8192, 7680).1, 256);
        assert_eq!(view_origin(512, 480, 1, false, 8192, 7680).1, 480);
        assert_eq!(view_origin(256, 1024, 1, false, 8192, 7680).1, 1024);
    }

    #[test]
    fn collision_eligibility_matches_the_asymmetric_macro() {
        let collision = COLLISION as u16;
        let similar = IGNORE_SIMILAR as u16;
        assert!(collision_eligible(0, NONSOLID as u16, false, 1, 0));
        assert!(!collision_eligible(NONSOLID as u16, 0, false, 1, 0));
        assert!(!collision_eligible(DISAPPEARING as u16, 0, false, 1, 0));
        assert!(collision_eligible(collision, 0, false, 1, 0));
        assert!(!collision_eligible(collision, collision, false, 1, 0));
        assert!(collision_eligible(similar, 0, true, 0, 1));
        assert!(!collision_eligible(similar, similar, true, 0, 1));
        assert!(collision_eligible(similar, similar, false, 0, 1));
        assert!(!collision_eligible(0, 0, false, 0, 0));
        assert!(collision_eligible(0, 0, true, 0, 1));
        assert!(collision_eligible(
            PRE_PROCESS_BIT | POST_PROCESS_BIT | CHANGE_BITS,
            0,
            true,
            1,
            0
        ));
    }

    #[test]
    fn primitive_insertion_preserves_head_tail_and_neighbor_order() {
        let mut display = DisplayPool::new();
        for _ in 0..5 {
            display.alloc().unwrap();
        }
        display.insert_before(0, None);
        display.insert_before(1, None);
        display.insert_before(2, Some(0));
        display.insert_before(3, Some(1));
        assert_eq!(display.order(), vec![2, 0, 3, 1]);
    }

    #[test]
    fn primitive_pool_allocates_in_order_and_reuses_frees_lifo() {
        let mut display = DisplayPool::new();
        for index in 0..330 {
            assert_eq!(display.alloc(), Some(index));
            display.get_mut(index).kind = STAMP_PRIMITIVE;
        }
        display.free(0);
        display.free(1);
        assert_eq!(display.alloc(), Some(1));
        assert_eq!(display.alloc(), Some(0));
        assert!(display.alloc().is_none());
        assert!((0..330).all(|index| display.get(index).kind == STAMP_PRIMITIVE));
    }

    #[test]
    fn scaler_and_view_discriminants_match_header_values() {
        assert_eq!(SCALE_STEP, 0);
        assert_eq!(SCALE_TRILINEAR, 3);
        assert_eq!(ViewState::Stable as u32, 0);
        assert_eq!(ViewState::Scroll as u32, 1);
        assert_eq!(ViewState::Change as u32, 2);
    }
}
