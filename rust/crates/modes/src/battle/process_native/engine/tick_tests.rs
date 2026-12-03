//! Parent characterization of one frame: visit order, retirement before
//! drawing, insertion during postprocess and the skipped-frame schedule.
use super::*;
use std::cell::{Cell, RefCell};
use uqm_engine::battle::flags::POINT_PRIMITIVE;
use uqm_engine::battle::{Battle, ElementHook};

thread_local! {
    static VISITS: RefCell<Vec<(&'static str, u8)>> = const { RefCell::new(Vec::new()) };
    static INSERT_BEFORE: Cell<Option<ElementId>> = const { Cell::new(None) };
}

fn visit(phase: &'static str, e: ElementId) {
    VISITS.with(|visits| visits.borrow_mut().push((phase, e.slot())));
}

const RECORD_PRE: ElementHook = ElementHook::new("battle::tick_pre", record_pre);
const RECORD_POST: ElementHook = ElementHook::new("battle::tick_post", record_post);
const RECORD_DEATH: ElementHook = ElementHook::new("battle::tick_death", record_death);
const INSERT_DURING_POST: ElementHook = ElementHook::new("battle::tick_insert", insert_during_post);

fn record_pre(_: &mut Cx<'_>, e: ElementId) {
    visit("pre", e);
}

fn record_post(_: &mut Cx<'_>, e: ElementId) {
    visit("post", e);
}

fn record_death(_: &mut Cx<'_>, e: ElementId) {
    visit("death", e);
}

fn insert_during_post(cx: &mut Cx<'_>, e: ElementId) {
    visit("post", e);
    if let Some(before) = INSERT_BEFORE.with(Cell::take) {
        let inserted = unlinked(cx);
        cx.insert_before(inserted, Some(before));
    }
}

fn unlinked(cx: &mut Cx<'_>) -> ElementId {
    let e = cx
        .alloc_element()
        .unwrap_or_else(|| panic!("tick fixture pool is full"));
    cx.primitive_style_mut(e).kind = POINT_PRIMITIVE;
    let state = cx.element_mut(e);
    state.flags = NONSOLID as u16;
    state.life = 1;
    state.pre = Some(RECORD_PRE);
    state.post = Some(RECORD_POST);
    state.current.location = Point { x: 1000, y: 1000 };
    state.next.location = state.current.location;
    e
}

fn linked(cx: &mut Cx<'_>) -> ElementId {
    let e = unlinked(cx);
    cx.put(e);
    e
}

fn with_arena(body: impl FnOnce(&mut Cx<'_>)) {
    VISITS.with(|visits| visits.borrow_mut().clear());
    let mut game = uqm_engine::Game::new();
    game.kernel.reset_element_capacity(8);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    init_display_list(&mut cx, true);
    body(&mut cx);
}

/// Run the simulation half of one frame and return the drawn element slots.
fn frame(cx: &mut Cx<'_>, view: ViewState, scroll: (i16, i16)) -> Vec<u8> {
    preprocess_queue(cx, SCALE_STEP);
    postprocess_queue(cx, view, scroll.0, scroll.1, SCALE_STEP);
    let order = cx.kernel.display.order();
    let mut live = Vec::new();
    let mut next = cx.elements().head();
    while let Some(e) = next {
        live.push((cx.elements()[e].prim_index, e.slot()));
        next = cx.elements().succ(e);
    }
    cx.clear_display_order();
    order
        .into_iter()
        .map(|index| {
            live.iter()
                .find(|(prim, _)| *prim == index)
                .map(|(_, slot)| *slot)
                .unwrap_or_else(|| panic!("drawn primitive {index} has no live element"))
        })
        .collect()
}

fn visits() -> Vec<(&'static str, u8)> {
    VISITS.with(|visits| visits.take())
}

#[test]
fn a_frame_visits_in_link_order_and_retires_the_dead_before_drawing() {
    with_arena(|cx| {
        let a = linked(cx);
        let b = linked(cx);
        let dying = linked(cx);
        cx.element_mut(dying).life = 0;
        cx.element_mut(dying).death = Some(RECORD_DEATH);
        let drawn = frame(cx, ViewState::Stable, (0, 0));
        assert_eq!(
            visits(),
            [
                ("pre", a.slot()),
                ("pre", b.slot()),
                ("death", dying.slot()),
                ("post", a.slot()),
                ("post", b.slot()),
            ]
        );
        assert_eq!(drawn, [a.slot(), b.slot()]);
        assert!(!cx.elements().contains(dying));
    });
}

#[test]
fn an_element_inserted_during_postprocess_is_preprocessed_and_stops_the_scroll() {
    with_arena(|cx| {
        let a = linked(cx);
        let b = linked(cx);
        cx.element_mut(a).post = Some(INSERT_DURING_POST);
        INSERT_BEFORE.with(|before| before.set(Some(b)));
        let drawn = frame(cx, ViewState::Scroll, (8, 4));
        let inserted = cx
            .elements()
            .succ(a)
            .unwrap_or_else(|| panic!("inserted element follows its creator"));
        assert_eq!(
            visits(),
            [
                ("pre", a.slot()),
                ("pre", b.slot()),
                ("post", a.slot()),
                ("pre", inserted.slot()),
                ("post", inserted.slot()),
                ("post", b.slot()),
            ]
        );
        assert_eq!(drawn, [a.slot(), inserted.slot(), b.slot()]);
        // The original scroll moves only the elements before the insertion.
        assert_eq!(cx.element(a).current.location, Point { x: 1008, y: 1004 });
        assert_eq!(
            cx.element(inserted).current.location,
            Point { x: 1000, y: 1000 }
        );
        assert_eq!(cx.element(b).current.location, Point { x: 1000, y: 1000 });
    });
}

#[test]
fn skipped_frames_follow_the_combat_speed_mask() {
    let schedule = |start: u16, frames: usize| {
        let mut counter = start;
        (0..frames)
            .map(|_| super::super::queue_view::draw_frame(&mut counter))
            .collect::<Vec<_>>()
    };
    assert_eq!(schedule(0x0001, 4), [true; 4]);
    assert_eq!(schedule(0x0201, 4), [true, false, true, false]);
    assert_eq!(
        schedule(0x0301, 6),
        [true, false, false, true, false, false]
    );
    assert_eq!(schedule(0xff01, 3), [false; 3]);
}

#[test]
fn flight_advances_hooks_in_status_and_drains_a_skipped_space_frame() {
    use crate::battle::battle_native::RunningBattle;
    use uqm_engine::battle::QueueContext;
    use uqm_engine::graphics::context::LoadedContext;
    use uqm_engine::world::activity::activity_kinds::IN_INTERPLANETARY;

    fn record_status(cx: &mut Cx<'_>, element: ElementId) {
        assert_eq!(cx.b.queue_context, QueueContext::Status);
        record_pre(cx, element);
    }

    with_arena(|cx| {
        let space = LoadedContext::create(&cx.kernel.renderer, c"flight queue space");
        cx.kernel.space_context = Some(space.context());
        cx.world.set_activity(IN_INTERPLANETARY);
        cx.b.nth_frame = 0x0303;
        let mut flight = RunningBattle::start_flight(cx);
        let element = linked(cx);
        cx.element_mut(element).pre =
            Some(ElementHook::new("battle::flight_status", record_status));
        cx.b.queue_context = QueueContext::Space;
        flight.advance(cx);
        assert_eq!(
            visits(),
            [("pre", element.slot()), ("post", element.slot())]
        );
        assert_eq!(cx.b.queue_context, QueueContext::Space);
        assert_eq!(cx.b.nth_frame, 0x0302);
        assert!(cx.kernel.display.order().is_empty());
        flight.finish_flight(cx);
        assert!(cx.elements().contains(element));
    });
}
