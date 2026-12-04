use super::super::lifecycle::DialogueKind;
use uqm_engine::species::{conv, ship};
use uqm_engine::{StoryKey, World};

struct Route {
    external_id: u32,
    ship: u8,
    first_script: DialogueKind,
}

macro_rules! conversations {
    ($($name:ident = $external:ident => ($ship:ident, $script:ident)),+ $(,)?) => {
        /// Campaign conversation identity, before story-dependent script selection.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Conversation { $($name),+ }

        impl Conversation {
            const ALL: [Self; [$(Self::$name),+].len()] = [$(Self::$name),+];

            const fn route(self) -> Route {
                match self {
                    $(Self::$name => Route {
                        external_id: conv::$external,
                        ship: ship::$ship,
                        first_script: DialogueKind::$script,
                    }),+
                }
            }

            pub const fn external_id(self) -> u32 { self.route().external_id }

            pub(super) const fn ship(self) -> u8 { self.route().ship }

            pub(in crate::comm) const fn first_script(self) -> DialogueKind { self.route().first_script }
        }

        impl TryFrom<u32> for Conversation {
            type Error = UnknownConversation;

            fn try_from(id: u32) -> Result<Self, Self::Error> {
                Self::ALL
                    .into_iter()
                    .find(|conversation| conversation.external_id() == id)
                    .ok_or(UnknownConversation { id })
            }
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownConversation {
    pub id: u32,
}

impl std::fmt::Display for UnknownConversation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown conversation ID {}", self.id)
    }
}

impl std::error::Error for UnknownConversation {}

conversations! {
    Arilou = ARILOU => (ARILOU_SHIP, Arilou),
    Chmmr = CHMMR => (CHMMR_SHIP, Chmmr),
    Commander = COMMANDER => (HUMAN_SHIP, Comandr),
    Orz = ORZ => (ORZ_SHIP, Orz),
    Pkunk = PKUNK => (PKUNK_SHIP, Pkunk),
    Shofixti = SHOFIXTI => (SHOFIXTI_SHIP, Shofixt),
    Spathi = SPATHI => (SPATHI_SHIP, Spathi),
    Supox = SUPOX => (SUPOX_SHIP, Supox),
    Thradd = THRADD => (THRADDASH_SHIP, Thradd),
    Utwig = UTWIG => (UTWIG_SHIP, Utwig),
    Vux = VUX => (VUX_SHIP, Vux),
    Yehat = YEHAT => (YEHAT_SHIP, Yehat),
    Melnorme = MELNORME => (MELNORME_SHIP, Melnorm),
    Druuge = DRUUGE => (DRUUGE_SHIP, Druuge),
    Ilwrath = ILWRATH => (ILWRATH_SHIP, Ilwrath),
    Mycon = MYCON => (MYCON_SHIP, Mycon),
    Slylandro = SLYLANDRO => (SLYLANDRO_SHIP, Slyland),
    Umgah = UMGAH => (UMGAH_SHIP, Umgah),
    Urquan = URQUAN => (URQUAN_SHIP, Urquan),
    Zoqfotpik = ZOQFOTPIK => (ZOQFOTPIK_SHIP, Zoqfot),
    Syreen = SYREEN => (SYREEN_SHIP, Syreen),
    Blackurq = BLACKURQ => (BLACK_URQUAN_SHIP, Blackur),
    TalkingPet = TALKING_PET => (UMGAH_SHIP, Talkpet),
    SlylandroHome = SLYLANDRO_HOME => (SLYLANDRO_SHIP, Slyhome),
    UrquanDrone = URQUAN_DRONE => (URQUAN_DRONE_SHIP, Urquan),
    YehatRebel = YEHAT_REBEL => (YEHAT_REBEL_SHIP, Rebel),
}

pub(super) fn ship_conversation(race: u8) -> Option<Conversation> {
    Some(match race {
        ship::ARILOU_SHIP => Conversation::Arilou,
        ship::CHMMR_SHIP => Conversation::Chmmr,
        ship::ORZ_SHIP => Conversation::Orz,
        ship::PKUNK_SHIP => Conversation::Pkunk,
        ship::SHOFIXTI_SHIP => Conversation::Shofixti,
        ship::SPATHI_SHIP => Conversation::Spathi,
        ship::SUPOX_SHIP => Conversation::Supox,
        ship::THRADDASH_SHIP => Conversation::Thradd,
        ship::UTWIG_SHIP => Conversation::Utwig,
        ship::VUX_SHIP => Conversation::Vux,
        ship::YEHAT_SHIP => Conversation::Yehat,
        ship::MELNORME_SHIP => Conversation::Melnorme,
        ship::DRUUGE_SHIP => Conversation::Druuge,
        ship::ILWRATH_SHIP => Conversation::Ilwrath,
        ship::MYCON_SHIP => Conversation::Mycon,
        ship::SLYLANDRO_SHIP => Conversation::Slylandro,
        ship::UMGAH_SHIP => Conversation::Umgah,
        ship::URQUAN_SHIP => Conversation::Urquan,
        ship::ZOQFOTPIK_SHIP => Conversation::Zoqfotpik,
        ship::BLACK_URQUAN_SHIP => Conversation::Blackurq,
        ship::YEHAT_REBEL_SHIP => Conversation::YehatRebel,
        ship::URQUAN_DRONE_SHIP => Conversation::UrquanDrone,
        _ => return None,
    })
}

/// The encounter trace names the drone's authored script, not its fleet.
pub(super) fn dialogue_dispatch_id(conversation: Option<Conversation>) -> u32 {
    match conversation {
        Some(Conversation::UrquanDrone) => conv::URQUAN,
        Some(id) => id.external_id(),
        None => conv::INVALID,
    }
}

pub(super) fn restored_conversation(world: &World) -> Conversation {
    let flags = world.story_state(StoryKey::GLOBAL_FLAGS_AND_DATA);
    if world.story_state(StoryKey::FOUND_PLUTO_SPATHI) == 1 {
        Conversation::Spathi
    } else if flags == 0 {
        Conversation::TalkingPet
    } else if flags & ((1 << 4) | (1 << 5)) != 0 {
        Conversation::Ilwrath
    } else {
        Conversation::Chmmr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogue_dispatch_trace_preserves_the_probe_alias_and_unmapped_ship_marker() {
        let drone = ship_conversation(ship::URQUAN_DRONE_SHIP).unwrap();
        assert_eq!(drone.external_id(), conv::URQUAN_DRONE);
        assert_eq!(dialogue_dispatch_id(Some(drone)), conv::URQUAN);
        assert_eq!(
            dialogue_dispatch_id(Some(Conversation::YehatRebel)),
            conv::YEHAT_REBEL
        );
        assert_eq!(
            dialogue_dispatch_id(ship_conversation(ship::HUMAN_SHIP)),
            conv::INVALID
        );
    }

    #[test]
    fn restored_conversation_preserves_pluto_and_global_flag_precedence() {
        let mut world = World::new();
        world.story = Some(uqm_engine::world::story::StoryState::new());
        for (pluto, flags, expected) in [
            (1, 0, conv::SPATHI),
            (1, 0x30, conv::SPATHI),
            (0, 0, conv::TALKING_PET),
            (0, 0x10, conv::ILWRATH),
            (0, 0x20, conv::ILWRATH),
            (0, 0x30, conv::ILWRATH),
            (0, 1, conv::CHMMR),
        ] {
            world.set_story_state(StoryKey::FOUND_PLUTO_SPATHI, pluto);
            world.set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, flags);
            assert_eq!(restored_conversation(&world).external_id(), expected);
        }
    }
}
