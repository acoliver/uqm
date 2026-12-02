use super::*;
use crate::comm::dispatch::Conversation;
use uqm_engine::species::conv;

#[test]
fn conversation_table_preserves_every_first_pass_and_unknown_id() {
    use DialogueKind::*;
    let expected = [
        Some(Arilou),
        Some(Chmmr),
        Some(Comandr),
        Some(Orz),
        Some(Pkunk),
        Some(Shofixt),
        Some(Spathi),
        Some(Supox),
        Some(Thradd),
        Some(Utwig),
        Some(Vux),
        Some(Yehat),
        Some(Melnorm),
        Some(Druuge),
        Some(Ilwrath),
        Some(Mycon),
        Some(Slyland),
        Some(Umgah),
        Some(Urquan),
        Some(Zoqfot),
        Some(Syreen),
        Some(Blackur),
        Some(Talkpet),
        Some(Slyhome),
        Some(Urquan),
        Some(Rebel),
    ];
    for (conversation, kind) in expected.into_iter().enumerate() {
        assert_eq!(
            Conversation::try_from(conversation as u32)
                .ok()
                .map(Conversation::first_script),
            kind
        );
    }
    for unknown in [conv::INVALID, conv::INVALID + 1, u32::MAX] {
        assert!(Conversation::try_from(unknown).is_err());
    }
}

#[test]
#[serial_test::serial]
fn host_lifecycle_runs_each_registered_race() {
    crate::comm::with_test_context(|cx| {
        cx.world.story = Some(uqm_engine::world::story::StoryState::new());
        let mut comm = Comm::new();
        for &kind in DialogueKind::ALL {
            initialize(&mut comm, kind, cx);
            assert!(comm.comm_data().unwrap().alien_frame_res.is_some());
            let first = session(&mut comm, cx, kind);
            let second = session(&mut comm, cx, kind);
            assert!(first.definition.alien_frame_res.is_some());
            assert_eq!(
                first.definition.alien_frame_res,
                second.definition.alien_frame_res
            );
            assert_eq!(first.script(), Some(kind));
            assert_eq!(second.script(), Some(kind));
        }
    });
}

#[test]
fn initialization_skips_unknown_ids_without_replacing_the_session() {
    crate::comm::with_test_context(|cx| {
        cx.world.story = Some(uqm_engine::world::story::StoryState::new());
        let mut comm = Comm::new();
        assert!(Conversation::try_from(u32::MAX).is_err());
        assert!(comm.comm_data().is_none());
        initialize(&mut comm, DialogueKind::Arilou, cx);
        let frame = comm.comm_data().unwrap().alien_frame_res;
        assert!(frame.is_some());
        assert!(Conversation::try_from(conv::INVALID).is_err());
        assert_eq!(comm.comm_data().unwrap().alien_frame_res, frame);
    });
}

#[test]
fn commander_first_pass_configures_content_before_the_selected_script_pass() {
    crate::comm::with_test_context(|cx| {
        cx.world.story = Some(uqm_engine::world::story::StoryState::new());
        let mut comm = Comm::new();
        for radios in [0, 1] {
            cx.world
                .set_story_state(StoryKey::RADIOACTIVES_PROVIDED, radios);
            cx.world.set_story_state(StoryKey::BATTLE_SEGUE, 1);
            initialize(&mut comm, DialogueKind::Comandr, cx);
            assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 1);
            let first = comm.comm_data().unwrap();
            assert_eq!(first.script, None);
            let width = first.alien_text_width;
            let selected = session(&mut comm, cx, DialogueKind::Comandr);
            assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 0);
            assert_eq!(selected.definition.alien_text_width, width);
            assert_eq!(
                selected.definition.conversation_phrases_res,
                Some(c"comm.commander.dialogue")
            );
            assert_eq!(selected.script(), Some(DialogueKind::Comandr));
        }
    });
}

#[test]
fn external_ids_route_to_the_shipped_dialogue_resources() {
    use crate::comm::dispatch::race_descriptor;
    let resources = [
        c"comm.arilou.dialogue",
        c"comm.chmmr.dialogue",
        c"comm.commander.dialogue",
        c"comm.orz.dialogue",
        c"comm.pkunk.dialogue",
        c"comm.shofixti.dialogue",
        c"comm.spathi.dialogue",
        c"comm.supox.dialogue",
        c"comm.thraddash.dialogue",
        c"comm.utwig.dialogue",
        c"comm.vux.dialogue",
        c"comm.yehat.dialogue",
        c"comm.melnorme.dialogue",
        c"comm.druuge.dialogue",
        c"comm.ilwrath.dialogue",
        c"comm.mycon.dialogue",
        c"comm.probe.dialogue",
        c"comm.umgah.dialogue",
        c"comm.urquan.dialogue",
        c"comm.zoqfotpik.dialogue",
        c"comm.syreen.dialogue",
        c"comm.kohrah.dialogue",
        c"comm.talkingpet.dialogue",
        c"comm.slylandro.dialogue",
        c"comm.urquan.dialogue",
        c"comm.yehat.rebel.dialogue",
    ];
    crate::comm::with_test_context(|cx| {
        cx.world.story = Some(uqm_engine::world::story::StoryState::new());
        let mut comm = Comm::new();
        for (raw, resource) in resources.into_iter().enumerate() {
            let id = Conversation::try_from(raw as u32).unwrap();
            assert_eq!(id.external_id(), raw as u32);
            let selected = race_descriptor(&mut comm, cx, id);
            assert_eq!(
                selected.definition.conversation_phrases_res,
                Some(resource),
                "ID {raw}"
            );
        }
        for raw in [conv::INVALID, conv::INVALID + 1, u32::MAX] {
            let error = Conversation::try_from(raw).unwrap_err();
            assert_eq!(error.id, raw);
            assert_eq!(error.to_string(), format!("unknown conversation ID {raw}"));
        }
    });
}
