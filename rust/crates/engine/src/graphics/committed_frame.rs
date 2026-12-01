//! Immutable engine composition inputs, distinct from device readback.
use super::{canvas::Canvas, dcq::Screen, geometry::Rect};
use crate::host::{Layer, PresentFrame};

pub(super) struct CommittedFrame {
    main: Canvas,
    transition: Option<(Canvas, Rect)>,
    transition_amount: i32,
    fade: i32,
    system_box: Option<Rect>,
    force_redraw: i32,
}

impl CommittedFrame {
    pub fn new(
        screens: &[Canvas],
        force_redraw: i32,
        transition_amount: i32,
        transition_clip: Rect,
        fade: i32,
        system_box: Option<Rect>,
    ) -> Self {
        Self {
            main: screens[Screen::Main.index()].clone(),
            transition: (transition_amount != 255)
                .then(|| (screens[Screen::Transition.index()].clone(), transition_clip)),
            transition_amount,
            fade,
            system_box,
            force_redraw,
        }
    }

    pub fn view(&self) -> PresentFrame<'_> {
        let mut layers = vec![Layer::Screen {
            screen: Screen::Main as i32,
            canvas: &self.main,
            alpha: 255,
            rect: None,
        }];
        if let Some((canvas, clip)) = &self.transition {
            layers.push(Layer::Screen {
                screen: Screen::Transition as i32,
                canvas,
                alpha: (255 - self.transition_amount) as u8,
                rect: Some(*clip),
            });
        }
        if self.fade != 255 {
            layers.push(Layer::Color {
                rgba: if self.fade < 255 {
                    [0, 0, 0, (255 - self.fade) as u8]
                } else {
                    [255, 255, 255, (self.fade - 255) as u8]
                },
            });
        }
        if let Some(rect) = self.system_box {
            layers.push(Layer::Screen {
                screen: Screen::Main as i32,
                canvas: &self.main,
                alpha: 255,
                rect: Some(rect),
            });
        }
        PresentFrame {
            force_redraw: self.force_redraw,
            transition: self.transition_amount,
            fade: self.fade,
            layers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::canvas::PixelFormat;

    #[test]
    fn snapshot_keeps_transition_fade_and_unfaded_system_box_order() {
        let mut screens: Vec<_> = Screen::ALL
            .iter()
            .map(|_| Canvas::new(PixelFormat::Rgbx, 2, 2))
            .collect();
        screens[Screen::Main.index()].set_pixel(0, 0, 0x3143_6300);
        screens[Screen::Transition.index()].set_pixel(0, 0, 0x7197_c100);
        let clip = Rect::new(0, 0, 1, 1);
        let system = Rect::new(1, 1, 1, 1);
        for (fade, rgba) in [(220, [0, 0, 0, 35]), (300, [255, 255, 255, 45])] {
            let committed = CommittedFrame::new(&screens, 3, 200, clip, fade, Some(system));
            let view = committed.view();
            assert_eq!(
                (view.force_redraw, view.transition, view.fade),
                (3, 200, fade)
            );
            let [Layer::Screen {
                screen: 0,
                canvas: main,
                alpha: 255,
                rect: None,
            }, Layer::Screen {
                screen: 2,
                canvas: transition,
                alpha: 55,
                rect: Some(area),
            }, Layer::Color { rgba: color }, Layer::Screen {
                screen: 0,
                canvas: overlay,
                alpha: 255,
                rect: Some(top),
            }] = view.layers.as_slice()
            else {
                panic!("composition order changed");
            };
            assert_eq!((*area, *color, *top), (clip, rgba, system));
            assert_eq!(main.pixel(0, 0), 0x3143_6300);
            assert_eq!(transition.pixel(0, 0), 0x7197_c100);
            assert_eq!(overlay.words(), main.words());
        }
        let committed = CommittedFrame::new(&screens, 1, 255, clip, 255, None);
        screens[Screen::Main.index()].set_pixel(0, 0, 0);
        let view = committed.view();
        let [Layer::Screen { canvas, .. }] = view.layers.as_slice() else {
            panic!("unchanged frame should contain only the main layer");
        };
        assert_eq!(canvas.pixel(0, 0), 0x3143_6300);
    }
}
