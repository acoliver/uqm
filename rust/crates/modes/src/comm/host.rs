#[cfg(test)]
mod local_tests;

mod chmmr;

use crate::comm::races::script::*;
use crate::comm::Comm;
use std::ffi::CString;
use uqm_engine::StoryKey;

use crate::ui::sis::draw_landers;

use crate::comm::comm_abi::alien_talk_segue;

use super::{lifecycle::Handler, response::ResponseEntry};

pub(crate) struct Host<'a, 'b, H> {
    pub comm: &'a mut Comm,
    pub cx: &'a mut uqm_engine::battle::Cx<'b>,
    handler: std::marker::PhantomData<fn(H)>,
}

impl<'a, 'b, H> Host<'a, 'b, H> {
    pub fn new(comm: &'a mut Comm, cx: &'a mut uqm_engine::battle::Cx<'b>) -> Self {
        Self {
            comm,
            cx,
            handler: std::marker::PhantomData,
        }
    }
}

fn response_text(
    comm: &Comm,
    phrase: PhraseId,
    fragments: &[TextFragment],
) -> Result<CString, &'static str> {
    let phrase_text = |id: PhraseId| {
        let index = id.table_index();
        comm.display
            .phrases
            .as_ref()
            // Authored response IDs name exact entries; the legacy table lookup wraps.
            .filter(|table| usize::from(index) < table.len())
            .and_then(|table| table.phrase(index))
            .and_then(|entry| entry.text)
            .ok_or("response phrase has no text")
    };
    if fragments.is_empty() {
        let text = phrase_text(phrase)?;
        return Ok(CString::new(text).unwrap_or_else(|_| unreachable!("table text holds no NUL")));
    }
    let mut text = Vec::new();
    for &fragment in fragments {
        let part = match fragment {
            TextFragment::Name(name) => crate::comm::ffi::admitted_name(comm, name),
            TextFragment::Phrase(id) => phrase_text(id)?,
        };
        text.extend(part.iter().copied().map_while(std::num::NonZeroU8::new));
    }
    assert!(
        text.len() < 2048,
        "constructed dialogue response exceeds shared buffer"
    );
    Ok(CString::from(text))
}

impl<H: Into<Handler>> DialogueHost<H> for Host<'_, '_, H> {
    fn get(&self, key: StoryKey) -> u8 {
        self.cx.world.story_state(key) as u8
    }

    fn set(&mut self, key: StoryKey, value: u8) {
        self.cx.world.set_story_state(key, u32::from(value));
    }

    fn npc(&mut self, phrase: i32) {
        let Ok(phrase) = u16::try_from(phrase) else {
            log::error!("authored NPC phrase {phrase} is out of range");
            return;
        };
        if let Some(id) = PhraseId::new(phrase) {
            crate::comm::ffi::npc_phrase(self.comm, TextFragment::Phrase(id), None);
        }
    }

    fn npc_name(&mut self, name: Name) {
        crate::comm::ffi::npc_phrase(self.comm, TextFragment::Name(name), None);
    }

    fn response(&mut self, phrase: u16, handler: H, fragments: &[TextFragment]) {
        let handler = handler.into();
        assert_eq!(
            self.comm.data.script(),
            Some(handler.script()),
            "offering response from a different script"
        );
        let Some(phrase) = PhraseId::new(phrase) else {
            log::error!("authored response must name a nonzero phrase");
            return;
        };
        let text = response_text(self.comm, phrase, fragments)
            .unwrap_or_else(|error| panic!("invalid dialogue response: {error}"));
        if let Ok(text) = text.into_string() {
            self.comm
                .responses_mut()
                .add_response(ResponseEntry::authored(phrase, text, handler));
        }
    }

    fn enabled(&self, phrase: u16) -> bool {
        self.comm.phrase_enabled(i32::from(phrase))
    }

    fn disable(&mut self, phrase: u16) {
        self.comm.disable_phrase(i32::from(phrase));
    }

    fn supplies(&self) -> Supplies {
        let cx = &*self.cx;
        let sis = &cx.world.data.flagship;
        Supplies {
            landers: sis.num_landers,
            fuel: sis.fuel_on_board,
            radioactives: sis.element_amounts[6],
        }
    }

    fn add_lander(&mut self) {
        let cx = &mut *self.cx;
        cx.world.data.flagship.num_landers += 1;
        draw_landers(cx.kernel, cx.world);
    }

    fn gauges(&mut self, crew: i16, fuel: i16, units: i32) {
        let cx = &mut *self.cx;
        crate::ui::sis::delta_sis_gauges(cx.kernel, cx.world, crew, fuel, units)
    }

    fn palette(&mut self, index: u16) {
        let comm = &mut *self.comm;

        if let Some(palette) = &mut comm
            .display
            .assets
            .as_mut()
            .unwrap_or_else(|| panic!("conversation assets not loaded"))
            .palette
        {
            palette.select(index);
        }
    }

    fn talk_segue(&mut self, track: u16) {
        let comm = &mut *self.comm;
        alien_talk_segue(comm, self.cx, track)
    }

    fn disable_animation(&mut self, index: usize) {
        self.comm.set_ambient_animation(index, false);
    }

    fn fade_palette(&mut self, index: u16, duration: i16) {
        let comm = &mut *self.comm;

        if let Some(palette) = &comm.assets().palette {
            palette.transform(&comm.presentation.renderer, index, duration);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_preparation_rejects_missing_text_and_invalid_fragments() {
        let mut comm = Comm::new();
        let first = PhraseId::new(1).unwrap();
        assert_eq!(
            response_text(&comm, first, &[]),
            Err("response phrase has no text")
        );
        comm.set_conversation_phrases(Some(
            uqm_engine::strings::owned_table::LoadedTextTable::new(vec![
                "éclair ".as_bytes().to_vec(),
                "船".as_bytes().to_vec(),
            ])
            .into(),
        ));
        assert_eq!(
            response_text(
                &comm,
                first,
                &[TextFragment::phrase(1), TextFragment::phrase(2)]
            )
            .unwrap(),
            c"éclair 船"
        );
        assert!(PhraseId::new(0).is_none());
        assert_eq!(
            response_text(&comm, first, &[TextFragment::phrase(3)]),
            Err("response phrase has no text")
        );
    }

    #[test]
    fn story_and_animation_effects_use_only_the_supplied_owners() {
        crate::comm::with_test_context(|cx| {
            cx.world.story = Some(uqm_engine::world::story::StoryState::new());
            cx.world.data.flagship.num_landers = 2;
            cx.world.data.flagship.fuel_on_board = 321;
            cx.world.data.flagship.element_amounts[6] = 17;
            let mut first = Comm::new();
            let second = Comm::new();
            {
                let mut host = Host::<crate::comm::races::arilou::Handler>::new(&mut first, cx);
                host.set(StoryKey::NEW_ALLIANCE_NAME, 3);
                assert_eq!(host.get(StoryKey::NEW_ALLIANCE_NAME), 3);
                assert_eq!(
                    host.alliance_fragments(20),
                    [
                        TextFragment::phrase(23),
                        TextFragment::Name(Name::Commander),
                        TextFragment::phrase(24)
                    ]
                );
                let supplies = host.supplies();
                assert_eq!(
                    (supplies.landers, supplies.fuel, supplies.radioactives),
                    (2, 321, 17)
                );
                host.disable_animation(2);
            }
            assert_eq!(cx.world.story_state(StoryKey::NEW_ALLIANCE_NAME), 3);
            assert_eq!(
                first.data.definition.alien_ambient_array[2].anim_flags,
                ANIM_DISABLED
            );
            assert_eq!(second.data.definition.alien_ambient_array[2].anim_flags, 0);
        });
    }
    #[test]
    #[serial_test::serial]
    fn supplied_names_are_copied_into_responses_and_admitted_to_real_speech() {
        use uqm_engine::sound::trackplayer;
        fn selected(comm: &mut Comm, _: &mut uqm_engine::battle::Cx<'_>, reference: u16) {
            comm.disable_phrase(reference as i32);
        }
        trackplayer::stop_track().unwrap();
        trackplayer::splice_track(Some("greeting"), Some("Hello "), None, None, vec![]).unwrap();
        crate::comm::with_test_context(|cx| {
            cx.world.data.flagship.commander_name[..5].copy_from_slice("Zoë\0".as_bytes());
            cx.world.data.flagship.ship_name[..4].copy_from_slice("船\0".as_bytes());
            let mut comm = Comm::new();
            comm.admit_conversation_names(cx.world).unwrap();
            use crate::comm::races::comandr::Handler as Commander;
            comm.data.script = Some(super::super::lifecycle::DialogueKind::Comandr);
            {
                let mut host = Host::<Commander>::new(&mut comm, cx);
                host.response(
                    71,
                    Commander::ByeBye,
                    &[
                        TextFragment::Name(Name::Commander),
                        TextFragment::Name(Name::Ship),
                    ],
                );
                host.npc_name(Name::Commander);
                host.npc_name(Name::Ship);
            }
            assert_eq!(comm.responses().get(0).unwrap().response_text, "Zoë船");
            assert_eq!(
                trackplayer::subtitle_history()[0].text.as_c_str(),
                c"Hello Zoë船"
            );
            cx.world.data.flagship.commander_name.fill(0);
            cx.world.data.flagship.ship_name.fill(0);
            assert_eq!(comm.responses().get(0).unwrap().response_text, "Zoë船");
            // The typed offer owns its text even when selected by a fixture callback.
            let offered = comm.responses().get(0).unwrap();
            let entry = super::super::response::ResponseEntry::new(
                offered.reference(),
                &offered.response_text,
                Some(selected),
            );
            comm.clear_responses();
            comm.responses_mut().add_response(entry);
            comm.responses_mut().select(0);
            assert_eq!(crate::comm::ffi::rust_execute_response(&mut comm, cx), 71);
            assert!(!comm.phrase_enabled(71));
        });
        trackplayer::stop_track().unwrap();
    }
}
