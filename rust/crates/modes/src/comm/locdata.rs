// Mode-owned conversation instances and retained presentation ABI values.
// @plan PLAN-20260314-COMM.P03
// @requirement EC-REQ-003, DS-REQ-004, SC-REQ-003

pub use super::lifecycle::DialogueKind;

#[cfg(test)]
use super::races::descriptor::AnimationDescriptor;
use super::races::descriptor::{CommDescriptor, MAX_ANIMATIONS};
use super::types::{CommData, TextAlign, TextValign};

// ===========================================================================
// The original structure names, kept by the comm session
// ===========================================================================

/// C `Color` struct: { BYTE r, g, b, a } — 4 bytes.
pub use uqm_engine::graphics::geometry::Color as CColor;

/// C `POINT` struct: { COORD x, y } where COORD = SIZE = SWORD = i16.
pub use uqm_engine::graphics::geometry::Point as CPoint;

/// C `Rect` struct (units.h / comm.h).
#[derive(Clone, Copy, Default)]
pub struct CRect {
    pub corner: CPoint,
    pub width: i16,
    pub height: i16,
}

pub use uqm_engine::battle::schema::GameRecord as CGameState;
pub use uqm_engine::world::SisState as CSisState;

/// Selected authored script and its encounter-local resource definition.
#[derive(Default)]
pub struct SessionData {
    pub definition: CommDescriptor,
    pub(super) script: Option<DialogueKind>,
}

impl SessionData {
    /// Build a presentation-only session without an authored script.
    pub fn new(definition: CommDescriptor) -> Self {
        Self {
            definition,
            script: None,
        }
    }

    pub(super) fn authored(definition: CommDescriptor, script: DialogueKind) -> Self {
        Self {
            definition,
            script: Some(script),
        }
    }

    pub fn script(&self) -> Option<DialogueKind> {
        self.script
    }
}

fn color_to_u32(c: CColor) -> u32 {
    ((c.r as u32) << 24) | ((c.g as u32) << 16) | ((c.b as u32) << 8) | (c.a as u32)
}

/// Copy a dialogue descriptor into the owned communication state.
pub fn session_view(ld: &SessionData) -> CommData {
    let mut ambient = [Default::default(); MAX_ANIMATIONS];
    let count = usize::from(ld.definition.num_animations).min(MAX_ANIMATIONS);
    ambient[..count].copy_from_slice(&ld.definition.alien_ambient_array[..count]);
    let definition = &ld.definition;
    CommData {
        script: ld.script(),
        alien_frame_res: definition.alien_frame_res,
        alien_font_res: definition.alien_font_res,
        alien_colormap_res: definition.alien_colormap_res,
        alien_song_res: definition.alien_song_res,
        alien_alt_song_res: definition.alien_alt_song_res,
        conversation_phrases_res: definition.conversation_phrases_res,
        alien_text_fcolor: color_to_u32(definition.alien_text_fcolor),
        alien_text_bcolor: color_to_u32(definition.alien_text_bcolor),
        alien_text_baseline_x: definition.alien_text_baseline.x,
        alien_text_baseline_y: definition.alien_text_baseline.y,
        alien_text_width: definition.alien_text_width,
        alien_text_align: TextAlign::from(definition.alien_text_align),
        alien_text_valign: TextValign::from(definition.alien_text_valign),
        alien_song_flags: definition.alien_song_flags,
        alien_transition_desc: definition.alien_transition_desc,
        alien_talk_desc: definition.alien_talk_desc,
        alien_number_speech: definition.alien_number_speech,
        num_animations: u32::from(definition.num_animations),
        alien_ambient_array: ambient,
    }
}

// ===========================================================================
// Tests — unit-testable without C linkage
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_conversion_preserves_script_identity() {
        let definition = crate::comm::races::chmmr::descriptor::descriptor();
        let authored = SessionData::authored(definition, DialogueKind::Chmmr);
        assert_eq!(session_view(&authored).script, Some(DialogueKind::Chmmr));
        assert_eq!(session_view(&SessionData::default()).script, None);
    }

    #[test]
    fn loaded_state_keeps_content_independent_of_its_resource_handles() {
        let mut first = SessionData::new(crate::comm::races::orz::descriptor::descriptor());
        let second = SessionData::new(first.definition.clone());
        first.definition.alien_ambient_array[12].block_mask = 0;
        assert_eq!(first.definition.alien_ambient_array[12].block_mask, 0);
        assert_eq!(
            session_view(&second).conversation_phrases_res,
            second.definition.conversation_phrases_res
        );
        assert_eq!(second.definition.alien_ambient_array[12].block_mask, 1024);
        assert_eq!(
            session_view(&second).alien_ambient_array[11].start_index,
            93
        );
        assert_eq!(session_view(&second).alien_ambient_array[12].block_mask, 0);
    }

    #[test]
    fn test_animation_desc_data_repr_c_size() {
        // AnimationDescriptor has 4×u16 + 2×u8 + pad + u32 — verify it's
        // at least the sum of field sizes (exact may include padding)
        let size = std::mem::size_of::<AnimationDescriptor>();
        // 4×u16(8) + 2×u8(2) + u32(4) = 14 minimum, padded to 16 likely
        assert!(size >= 14, "AnimationDescriptor too small: {}", size);
    }

    #[test]
    fn test_text_align_from_u32() {
        assert_eq!(TextAlign::from(0), TextAlign::Left);
        assert_eq!(TextAlign::from(1), TextAlign::Center);
        assert_eq!(TextAlign::from(2), TextAlign::Right);
        assert_eq!(TextAlign::from(99), TextAlign::Left);
    }

    #[test]
    fn test_text_valign_from_u32() {
        assert_eq!(TextValign::from(0), TextValign::Top);
        assert_eq!(TextValign::from(1), TextValign::Middle);
        assert_eq!(TextValign::from(2), TextValign::Bottom);
        assert_eq!(TextValign::from(99), TextValign::Top);
    }
}
