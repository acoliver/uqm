//! Production draw queue ordering, batching and no-swap flush contract.
#![forbid(unsafe_code)]
use std::sync::atomic::{AtomicUsize, Ordering};
use uqm_engine::graphics::state::{
    batch, batch_depth, callback, reset_batch, unbatch, wait_for_signal,
};
use uqm_engine::test_support::native_probe::{queue_sizes, rendered_frames, DrawQueue};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn ordered(expected: usize) {
    callback(move || assert_eq!(NEXT.fetch_add(1, Ordering::SeqCst), expected));
}

#[test]
fn nested_batches_publish_in_order_and_wait_flushes_without_a_presenter() {
    let _queue = DrawQueue::init();
    assert_eq!(batch_depth(), 0);
    unbatch();
    assert_eq!(batch_depth(), 0);
    batch();
    ordered(0);
    batch();
    ordered(1);
    assert_eq!(batch_depth(), 2);
    assert_eq!(queue_sizes().1, 0);
    unbatch();
    assert_eq!(queue_sizes().1, 0);
    wait_for_signal();
    assert_eq!(batch_depth(), 1);
    assert_eq!(NEXT.load(Ordering::SeqCst), 2);
    assert_eq!(queue_sizes(), (0, 0));
    assert_eq!(rendered_frames(), 1);
    reset_batch();
    assert_eq!(batch_depth(), 0);
    unbatch();
    assert_eq!(batch_depth(), 0);
}

#[test]
fn batch_capacity_drains_screen_pixels_before_the_tail_without_a_final_swap() {
    use uqm_engine::graphics::context::LoadedContext;
    use uqm_engine::graphics::dcq::{Screen, DCQ_MAX};
    use uqm_engine::graphics::drawable::LoadedDrawable;
    use uqm_engine::graphics::geometry::{Color, Point};
    use uqm_engine::graphics::state::{draw_on_screen, flush_ex};

    let _queue = DrawQueue::init();
    let screen = LoadedDrawable::display(0);
    let owner = LoadedContext::create(c"capacity drain");
    let context = owner.lease();
    context.set_frame(screen.lease().context_frame(0));
    let point = Point::new(3, 4);
    let pixel = || draw_on_screen(Screen::Main, |canvas| canvas.color_at(3, 4));
    let prefix = Color::rgb(31, 67, 99);
    let tail = Color::rgb(113, 151, 193);
    assert_eq!(queue_sizes(), (0, 0));
    assert_eq!(pixel(), Color::rgb(0, 0, 0));
    assert_eq!(rendered_frames(), 0);

    batch();
    batch();
    for _ in 0..DCQ_MAX - 1 {
        context.draw_point(prefix, point);
    }
    assert_eq!(batch_depth(), 2);
    assert_eq!(queue_sizes(), (DCQ_MAX - 1, 0));
    assert_eq!(pixel(), Color::rgb(0, 0, 0));
    assert_eq!(rendered_frames(), 0);

    context.draw_point(tail, point);
    assert_eq!(batch_depth(), 0);
    assert_eq!(queue_sizes(), (1, 1));
    assert_eq!(pixel(), prefix);
    assert_eq!(rendered_frames(), 1);

    flush_ex(true);
    assert_eq!(queue_sizes(), (0, 0));
    assert_eq!(pixel(), tail);
    assert_eq!(rendered_frames(), 2);
}

#[test]
#[serial_test::serial]
fn queued_stamp_commits_source_pixels_after_its_frame_and_owner_drop() {
    use uqm_engine::graphics::context::LoadedContext;
    use uqm_engine::graphics::dcq::Screen;
    use uqm_engine::graphics::drawable::{ContextFrame, LoadedDrawable};
    use uqm_engine::graphics::geometry::{Color, Point};
    use uqm_engine::graphics::state::{draw_on_screen, flush_ex};

    let _queue = DrawQueue::init();
    let display = LoadedDrawable::display(0);
    let context_owner = LoadedContext::create(c"queued source lifetime");
    let context = context_owner.lease();
    context.set_frame(ContextFrame::retain(display.first_frame()));
    let source = LoadedDrawable::create(0, 2, 2, 1).unwrap();
    let source_frame = ContextFrame::retain(source.first_frame());
    let expected = [
        Color::rgba(231, 17, 43, 255),
        Color::rgba(29, 197, 61, 255),
        Color::rgba(47, 83, 223, 255),
        Color::rgba(179, 131, 7, 255),
    ];
    source_frame.write_colors(&expected, 2, 2);
    let screen_pixels = || {
        draw_on_screen(Screen::Main, |canvas| {
            let mut pixels = [Color::default(); 4];
            canvas.read_colors(&mut pixels, 2, 2);
            pixels
        })
    };
    let before = screen_pixels();
    assert_eq!(before, [Color::rgba(0, 0, 0, 255); 4]);

    let pending = context.batch();
    context.draw_stamp(&source_frame, Point::new(0, 0));
    assert!(queue_sizes().0 > 0);
    drop(source_frame);
    drop(source);
    assert_eq!(queue_sizes().1, 0);
    assert_eq!(screen_pixels(), before);

    drop(pending);
    flush_ex(true);
    assert_eq!(queue_sizes(), (0, 0));
    assert_eq!(screen_pixels(), expected);
}

#[test]
fn ram_drawing_is_immediate_and_queued_drawing_reads_the_live_source_at_drain() {
    use uqm_engine::graphics::context::LoadedContext;
    use uqm_engine::graphics::dcq::Screen;
    use uqm_engine::graphics::drawable::LoadedDrawable;
    use uqm_engine::graphics::geometry::{Color, Point};
    use uqm_engine::graphics::state::{draw_on_screen, flush_ex};

    let _queue = DrawQueue::init();
    let display = LoadedDrawable::display(0);
    let screen_owner = LoadedContext::create(c"live queued source");
    let screen = screen_owner.lease();
    screen.set_frame(display.lease().context_frame(0));
    let ram_owner = LoadedContext::create(c"immediate RAM target");
    let ram = ram_owner.lease();
    let target_owner = LoadedDrawable::create(0, 1, 1, 1).unwrap();
    let target = target_owner.lease().context_frame(0);
    ram.set_frame(target.clone());
    let source_owner = LoadedDrawable::create(0, 1, 1, 1).unwrap();
    let source = source_owner.lease().context_frame(0);
    let first = Color::rgb(31, 67, 99);
    let changed = Color::rgb(113, 151, 193);
    source.write_colors(&[first], 1, 1);
    let pending = screen.batch();
    ram.draw_stamp(&source, Point::default());
    screen.draw_stamp(&source, Point::default());
    let mut actual = [Color::default()];
    target.read_colors(&mut actual, 1, 1);
    assert_eq!(actual, [first]);
    assert_eq!(
        draw_on_screen(Screen::Main, |canvas| canvas.color_at(0, 0)),
        Color::rgb(0, 0, 0)
    );
    source.write_colors(&[changed], 1, 1);
    drop(source);
    drop(source_owner);
    drop(pending);
    flush_ex(true);
    assert_eq!(
        draw_on_screen(Screen::Main, |canvas| canvas.color_at(0, 0)),
        changed
    );
    target.read_colors(&mut actual, 1, 1);
    assert_eq!(actual, [first]);
}
