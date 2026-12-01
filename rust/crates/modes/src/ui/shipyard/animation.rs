//! Palette-driven hangar animation, paced by the retained input session.
use super::*;
const HANGAR_ANIM_RATE: u32 = 15;
/// The hangar power lines, drawn through the shipyard's space context.
pub(super) struct PowerLines {
    pub(super) context: ContextLease,
    pub(super) frame: ContextFrame,
    pub(super) palette: PaletteCycle,
    pub(super) next_time: u32,
    pub(super) input: InputSession,
}
impl PowerLines {
    pub(super) fn draw(&mut self, force: bool) {
        let now = self.input.now().0;
        if now >= self.next_time || force {
            self.next_time = now.wrapping_add(ONE_SECOND / HANGAR_ANIM_RATE);
            self.palette.apply(self.context.renderer());
            self.context.draw_stamp(&self.frame, Point { x: 0, y: 0 });
            self.palette.advance();
        }
    }
}
