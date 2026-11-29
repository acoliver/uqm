//! Campaign title drawing over retained display resources.
use super::{rgb15, SIS_ORG_X, SIS_ORG_Y, SIS_TITLE_BOX_WIDTH, SIS_TITLE_HEIGHT, SIS_TITLE_WIDTH};
use std::ffi::{CStr, CString};
use uqm_engine::graphics::{
    context::ContextLease, drawable::ContextFrame, geometry::Extent, geometry::Point,
    geometry::Rect, geometry::TextAlign,
};
use uqm_engine::Kernel;

pub fn draw_title(kernel: &Kernel, screen_width: i32, text: &CStr) {
    let context = ContextLease::require(&kernel.renderer, kernel.off_screen_context);
    let screen = ContextFrame::retain(&kernel.renderer, kernel.screen);
    let font = kernel
        .tiny_font_lease()
        .unwrap_or_else(|| panic!("SIS title requires its tiny font"));
    let clip = Rect {
        corner: Point {
            x: (i32::from(SIS_ORG_X) + screen_width - 78 - i32::from(SIS_TITLE_BOX_WIDTH) + 1)
                as i16,
            y: SIS_ORG_Y - SIS_TITLE_HEIGHT,
        },
        extent: Extent {
            width: SIS_TITLE_WIDTH,
            height: SIS_TITLE_HEIGHT - 1,
        },
    };
    {
        context.set_frame(screen);
        context.set_clip(clip);
        context.set_font(&font);
        context.with_batch(|| {
            context.set_background(rgb15(0, 0, 20));
            context.clear();
            context.draw_text(
                &font,
                text.to_bytes(),
                Point {
                    x: SIS_TITLE_WIDTH >> 1,
                    y: SIS_TITLE_HEIGHT - 2,
                },
                TextAlign::Center,
                rgb15(27, 0, 27),
            );
        });
        context.clear_clip();
    };
}

pub fn draw_hyper_coords(kernel: &Kernel, screen_width: i32, point: Point) {
    draw_title(kernel, screen_width, &hyper_coord_text(point));
}

pub(super) fn hyper_coord_text(point: Point) -> CString {
    CString::new(format!(
        "{:03}.{} : {:03}.{}",
        (i32::from(point.x) / 10) as u32,
        (i32::from(point.x) % 10) as u32,
        (i32::from(point.y) / 10) as u32,
        (i32::from(point.y) % 10) as u32,
    ))
    .unwrap_or_else(|error| panic!("coordinate label contains a NUL: {error}"))
}
