use super::{records::PresentationState, script::Stamp, *};
use crate::starbase::ids::{DRIVE_TOP, JET_TOP, MODULE_TOP, NUM_MODULES, SHIP_PIECE_OFFSET};
use uqm_engine::graphics::{
    canvas::scale::TFB_SCALE_BILINEAR, canvas::scale::TFB_SCALE_NEAREST, geometry::Point,
};

pub(super) fn text(
    state: &PresentationState,
    string: &[u8],
    baseline: Point,
    fore: Color,
    back: Color,
) {
    let Some(font) = state.context.font_lease() else {
        return;
    };
    if state.text_effect == b'T' {
        state.context.draw_traced_text(
            &font,
            string,
            baseline,
            uqm_engine::graphics::geometry::TextAlign::Center,
            fore,
            back,
        );
    } else {
        state.context.draw_text(
            &font,
            string,
            baseline,
            uqm_engine::graphics::geometry::TextAlign::Center,
            fore,
        );
    }
}

pub(super) fn text_lines(state: &PresentationState, fore: Color, back: Color) {
    for line in &state.lines {
        text(state, &line.text, line.baseline, fore, back);
    }
}

pub(super) fn text_transition(
    input: &InputSession,
    state: &PresentationState,
    fore: Color,
    back: Color,
) {
    state.context.transition_source(Some(state.fade));
    let batch = state.context.batch();
    text_lines(state, fore, back);
    state.context.transition(input, Some(state.fade));
    drop(batch);
}

pub(super) fn generate_sis(cx: &Cx<'_>) -> Option<LoadedDrawable> {
    let context = ContextLease::require(&cx.kernel.renderer, cx.kernel.off_screen_context);
    let skeleton = LoadedDrawable::load(
        &cx.kernel.renderer,
        &cx.kernel.content(),
        c"graphics.flagshipskeleton",
    )
    .ok()?;
    let modules = LoadedDrawable::load(
        &cx.kernel.renderer,
        &cx.kernel.content(),
        c"graphics.outfitmodules",
    )
    .ok()?;
    let skeleton_frame = skeleton.lease().context_frame(0);
    let bounds = skeleton_frame.rect();
    let sis = LoadedDrawable::create(
        &cx.kernel.renderer,
        2,
        bounds.extent.width,
        bounds.extent.height,
        1,
    )?;
    let frame = sis.lease().context_frame(0);
    {
        context.set_frame(frame.clone());
        context.clear_clip();
        let background = crate::ui::rgb15(1, 1, 1);
        context.set_background(background);
        context.clear();
        frame.transparent_color(background);
        context.draw_stamp(&skeleton_frame, Point { x: 0, y: 0 });
        let flagship = &cx.world.data.flagship;
        for (pieces, top) in [
            (flagship.drive_slots.as_slice(), DRIVE_TOP),
            (flagship.jet_slots.as_slice(), JET_TOP),
            (flagship.module_slots.as_slice(), MODULE_TOP),
        ] {
            for (slot, &piece) in pieces.iter().enumerate() {
                if u16::from(piece) < NUM_MODULES {
                    context.draw_stamp(
                        &modules.lease().context_frame(usize::from(piece)),
                        Point {
                            x: top.x + slot as i16 * SHIP_PIECE_OFFSET,
                            y: top.y - 79,
                        },
                    );
                }
            }
        }
        drop(skeleton);
        drop(modules);
        frame.replace_hotspot(Point {
            x: bounds.extent.width / 2,
            y: bounds.extent.height / 2,
        });
    };
    context.flush();
    Some(sis)
}

pub(super) fn draw(cx: &Cx<'_>, state: &mut PresentationState, stamp: Stamp) {
    let Stamp {
        sis,
        frame: index,
        at,
        scale,
        angle,
    } = stamp;
    let kind = i32::from(sis);
    let source = if sis {
        if state.sis.is_none() {
            state.sis = generate_sis(cx);
        }
        &state.sis
    } else {
        &state.frame
    };
    let mut frame = source.as_ref().map_or_else(ContextFrame::default, |image| {
        image
            .lease()
            .context_frame(0)
            .wrapped_frame(if sis { 0 } else { index })
    });
    if angle != 0 {
        if angle != state.last_angle || kind != state.last_draw_kind {
            drop(state.rotated.take());
            state.rotated = LoadedDrawable::rotated(&frame, -angle);
            state.last_angle = angle;
            state.last_draw_kind = kind;
        }
        frame = state
            .rotated
            .as_ref()
            .map_or_else(ContextFrame::default, |image| {
                image.lease().context_frame(0)
            });
    }
    state.context.draw_scaled_stamp(
        &frame,
        at,
        scale,
        if sis {
            TFB_SCALE_NEAREST
        } else {
            TFB_SCALE_BILINEAR
        },
    );
}
