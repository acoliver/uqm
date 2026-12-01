use super::*;
use crate::graphics::{dcq::Screen, geometry::Color};
use crate::host::{Layer, PresentFrame};
use std::{cell::RefCell, rc::Rc};

type Events = Rc<RefCell<Vec<&'static str>>>;
const ORIGINAL: Color = Color::rgb(31, 67, 99);
const NEXT: Color = Color::rgb(113, 151, 193);

/// Draws through the renderer whose presentation it observes.
struct ReentrantObserver(Events, Renderer);

impl PresentObserver for ReentrantObserver {
    fn suppress_present(&mut self) -> bool {
        assert!(self.1.initialized());
        self.0.borrow_mut().push("suppress");
        false
    }

    fn capture(&mut self, count: u64, _: &[PresentationSample]) -> Option<u64> {
        assert_eq!(count, 1);
        self.1.draw_on_screen(Screen::Main, |canvas| {
            assert_eq!(canvas.color_at(3, 4), ORIGINAL);
            canvas.set_pixel(3, 4, canvas.map_rgba(NEXT.r, NEXT.g, NEXT.b, NEXT.a));
        });
        let events = self.0.clone();
        self.1.callback(move || events.borrow_mut().push("queued"));
        self.0.borrow_mut().push("capture");
        Some(9)
    }

    fn presented(&mut self, renderer: &Renderer, frame: Option<PresentedFrame>) {
        assert_eq!(renderer, &self.1);
        assert!(self.1.has_display());
        let frame = frame.unwrap_or_else(|| panic!("device readback"));
        assert_eq!((frame.count, frame.generation), (1, 9));
        assert_eq!(frame.rgba, [ORIGINAL.r, ORIGINAL.g, ORIGINAL.b, 255]);
        self.0.borrow_mut().push("presented");
        self.1.flush_ex(true);
    }
}

struct ReentrantDisplay(Events);

impl Display for ReentrantDisplay {
    fn present(
        &mut self,
        frame: &PresentFrame<'_>,
        capture: &mut dyn FnMut(u64, &[PresentationSample]) -> Option<u64>,
    ) -> Option<PresentedFrame> {
        let Layer::Screen { canvas, .. } = &frame.layers[0] else {
            panic!("first layer is the main screen");
        };
        assert_eq!(canvas.color_at(3, 4), ORIGINAL);
        let generation = capture(1, &[])?;
        assert_eq!(canvas.color_at(3, 4), ORIGINAL);
        self.0.borrow_mut().push("device");
        Some(PresentedFrame {
            count: 1,
            generation,
            width: 1,
            height: 1,
            rgba: vec![ORIGINAL.r, ORIGINAL.g, ORIGINAL.b, 255],
        })
    }

    fn record(&mut self, _: PresentationSample) {}

    #[cfg(feature = "debug-process")]
    fn native_window(&mut self, _: bool) -> (u32, (i32, i32, u32, u32)) {
        (0, (0, 0, 0, 0))
    }

    fn reconfigure(&mut self, _: i32, _: i32, _: i32) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn publication_callbacks_can_draw_and_append_work_without_changing_the_committed_pixels() {
    let events = Events::default();
    let renderer = Renderer::new();
    renderer.init(
        VideoMode::default(),
        Some(Presentation {
            display: Box::new(ReentrantDisplay(events.clone())),
            observer: Some(Box::new(ReentrantObserver(
                events.clone(),
                renderer.clone(),
            ))),
        }),
    );
    renderer.draw_on_screen(Screen::Main, |canvas| {
        canvas.set_pixel(
            3,
            4,
            canvas.map_rgba(ORIGINAL.r, ORIGINAL.g, ORIGINAL.b, 255),
        );
    });
    renderer.swap_buffers(Redraw::Yes);
    assert_eq!(
        *events.borrow(),
        ["suppress", "capture", "device", "presented", "queued"]
    );
    assert_eq!(
        renderer.draw_on_screen(Screen::Main, |canvas| canvas.color_at(3, 4)),
        NEXT
    );
    assert!(renderer.with(|g| g.display.as_ref().unwrap().observer.is_some()));
    drop(renderer.uninit());
}
