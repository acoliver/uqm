//! Resources retained by a menu across nested input and save/load calls.

use uqm_engine::graphics::{
    context::ContextLease, drawable::FrameId, drawable::LoadedDrawable, geometry::Point,
    geometry::TextAlign,
};
use uqm_engine::sound::resource_types::LoadedMusic;
use uqm_engine::world::SisState;

#[derive(Default)]
pub(super) struct MenuAssets {
    pub(super) art: Option<LoadedDrawable>,
    pub(super) modules: Option<LoadedDrawable>,
    pub(super) music: Option<LoadedMusic>,
}
impl MenuAssets {
    pub(super) fn art(&self) -> FrameId {
        self.art
            .as_ref()
            .map_or(uqm_engine::graphics::drawable::FrameId::NULL, |d| {
                d.first_frame()
            })
    }
    pub(super) fn modules(&self) -> FrameId {
        self.modules
            .as_ref()
            .map_or(uqm_engine::graphics::drawable::FrameId::NULL, |d| {
                d.first_frame()
            })
    }
}
/// Draw `buffer` with `context`'s font and foreground colour.
pub(super) fn text(context: &ContextLease, buffer: &str, baseline: Point, align: TextAlign) {
    let font = context
        .font_lease()
        .unwrap_or_else(|| panic!("menu text context has no font"));
    context.draw_text(
        &font,
        buffer.as_bytes(),
        baseline,
        align,
        context.foreground(),
    );
}
/// Draw a flagship piece through `graphics`.
pub(super) fn draw_piece(
    graphics: &crate::starbase::graphics::Graphics,
    sis: &SisState,
    frame: FrameId,
    piece: u16,
    slot: u16,
    blueprint: bool,
) {
    crate::starbase::draw::draw_ship_piece(
        graphics,
        &sis.module_slots,
        frame.bits(),
        piece,
        slot,
        blueprint,
    );
}

/// Nested modes supplied by the campaign composition, not acquired from ambient state.
pub struct MenuServices {
    pub communicate: fn(
        &mut uqm_engine::battle::Cx<'_>,
        &mut uqm_engine::observe::Io<'_>,
        crate::comm::dispatch::Conversation,
        crate::comm::CommOptions,
    ) -> u16,
    pub game_options: fn(
        &mut uqm_engine::battle::Cx<'_>,
        &mut uqm_engine::observe::Io<'_>,
    ) -> crate::front_end::gameopt::OptionsOutcome,
    pub ship_spin: fn(
        &mut uqm_engine::battle::Cx<'_>,
        &mut uqm_engine::observe::Io<'_>,
        u16,
        Option<&LoadedMusic>,
    ),
}
