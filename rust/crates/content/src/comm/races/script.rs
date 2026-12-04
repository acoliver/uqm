//! Shared boundary for dialogue scripts while the surrounding engine still uses C.

pub(crate) use crate::comm::races::descriptor::AnimationDescriptor;
pub(crate) use uqm_engine::StoryKey;

pub const ANIM_DISABLED: u8 = 1 << 7;
pub(crate) const ONE_SECOND: u16 = 840;
pub(crate) const FUEL_TANK_SCALE: u32 = 100;
/// One-based entry in the active conversation's phrase table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhraseId(std::num::NonZeroU16);

impl PhraseId {
    pub const fn new(reference: u16) -> Option<Self> {
        match std::num::NonZeroU16::new(reference) {
            Some(id) => Some(Self(id)),
            None => None,
        }
    }

    pub const fn get(self) -> u16 {
        self.0.get()
    }
    pub const fn table_index(self) -> u16 {
        self.get() - 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    Commander,
    Ship,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFragment {
    Phrase(PhraseId),
    Name(Name),
}

impl TextFragment {
    pub const fn phrase(reference: u16) -> Self {
        match PhraseId::new(reference) {
            Some(id) => Self::Phrase(id),
            None => panic!("authored fragment must name a phrase"),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Supplies {
    pub landers: u8,
    pub fuel: u32,
    pub radioactives: u16,
}

pub trait DialogueHost<H> {
    fn get(&self, key: StoryKey) -> u8;
    fn set(&mut self, key: StoryKey, value: u8);
    fn npc(&mut self, phrase: i32);
    fn npc_name(&mut self, name: Name);
    fn response(&mut self, phrase: u16, handler: H, fragments: &[TextFragment]);
    fn enabled(&self, phrase: u16) -> bool;
    fn disable(&mut self, phrase: u16);
    fn alliance_fragments(&self, first: u16) -> Vec<TextFragment> {
        let name = u16::from(self.get(StoryKey::NEW_ALLIANCE_NAME));
        let mut fragments = vec![TextFragment::phrase(first + name)];
        if name == 3 {
            fragments.extend([
                TextFragment::Name(Name::Commander),
                TextFragment::phrase(first + 4),
            ]);
        }
        fragments
    }
    fn supplies(&self) -> Supplies;
    fn add_lander(&mut self);
    fn gauges(&mut self, crew: i16, fuel: i16, units: i32);
    fn palette(&mut self, index: u16);
    fn talk_segue(&mut self, track: u16);
    fn disable_animation(&mut self, index: usize);
    fn fade_palette(&mut self, index: u16, duration: i16);
}

pub(crate) fn animation(
    start_index: u16,
    num_frames: u8,
    anim_flags: u8,
    frame_rate: (u16, u16),
    restart_rate: (u16, u16),
) -> AnimationDescriptor {
    AnimationDescriptor {
        start_index,
        num_frames,
        anim_flags,
        base_frame_rate: frame_rate.0,
        random_frame_rate: frame_rate.1,
        base_restart_rate: restart_rate.0,
        random_restart_rate: restart_rate.1,
        block_mask: 0,
    }
}
