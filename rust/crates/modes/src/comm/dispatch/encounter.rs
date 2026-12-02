//! Resource phases around the typed communication session.

use crate::comm::Comm;

use super::*;

pub(super) fn load_descriptor(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    conversation: Option<Conversation>,
) {
    let descriptor = descriptor_for_encounter(comm, cx, conversation);
    comm.install_descriptor(descriptor);
}

/// Run authored post effects before retiring the script. Abort and load
/// suppress post effects but still retire the encounter.
pub fn finish_dialogue(comm: &mut Comm, cx: &mut Cx<'_>) {
    let active = cx.world.activity() & (CHECK_ABORT | CHECK_LOAD) == 0;
    if active {
        if let Some(script) = comm.data.script() {
            script.post(comm, cx);
        }
        #[cfg(test)]
        if let Some(post) = comm.finish_probe.post.take() {
            post(comm, cx);
        }
    }
    #[cfg(test)]
    {
        comm.finish_probe.post = None;
        if let Some(uninit) = comm.finish_probe.uninit.take() {
            uninit(comm, cx);
        }
    }
    comm.data.script = None;
    if let Some(view) = comm.comm_data_mut() {
        view.script = None;
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct FinishProbe {
    pub(crate) post: Option<fn(&mut Comm, &mut Cx<'_>)>,
    pub(crate) uninit: Option<fn(&mut Comm, &mut Cx<'_>)>,
}

pub(super) fn fight_if_selected(cx: &mut Cx<'_>, io: &mut Io<'_>) -> u16 {
    let mut status = 0;
    let activity = cx.world.activity();
    if activity & (CHECK_ABORT | CHECK_LOAD) == 0 {
        if lobyte(activity) == IN_LAST_BATTLE && cx.world.data.game.glob_flags & CYBORG_ENABLED != 0
        {
            // SAFETY: encounter dispatch exclusively owns the live NPC queue.
            cx.world.npc_built_ships().reinit();
        }
        cx.world.set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 0);
        status = u16::from(
            cx.world.story_state(StoryKey::BATTLE_SEGUE) != 0
                && cx.world.npc_built_ships_ref().head().is_some(),
        );
        if status != 0 {
            crate::battle::encount_native::build_battle(cx.world, cx.kernel, RPG_PLAYER_NUM);
            crate::battle::encount_native::encounter_battle(cx, io);
        } else {
            cx.world.set_story_state(StoryKey::BATTLE_SEGUE, 0);
        }
    }
    status
}

pub(super) fn update_fleet(
    world: &mut World,
    id: LinkId<uqm_engine::world::queues::Encounter>,
    status: u16,
) {
    let queue = world.npc_built_ships_ref();
    let mut ships = [uqm_engine::world::queues::BriefShipInfo::default(); MAX_HYPER_SHIPS];
    let mut count = 0;
    let mut next = queue.head();
    while let Some(current) = next {
        let fragment = queue.get(current);
        next = queue.succ(current);
        ships[count] = uqm_engine::world::queues::BriefShipInfo {
            race_id: fragment.race_id,
            crew_level: fragment.crew_level,
            max_crew: fragment.max_crew,
            max_energy: fragment.max_energy,
        };
        count += 1;
    }
    let mut queue = world.encounters();
    let record = queue.get_mut(id);
    record.num_ships = count as u8;
    record.flags |= ENCOUNTER_REFORMING;
    if status == 0 {
        record.flags |= ONE_SHOT_ENCOUNTER;
    }
    record.ship_list[..count].copy_from_slice(&ships[..count]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn descriptor_install_runs_both_passes_and_keeps_the_selected_session() {
        crate::comm::with_test_context(|cx| {
            use crate::comm::locdata::DialogueKind;
            cx.world.story = Some(uqm_engine::world::story::StoryState::new());
            let mut comm = Comm::new();
            assert!(comm.race_scratch.spathi.is_none());
            cx.world
                .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 128);
            cx.world.set_story_state(StoryKey::BATTLE_SEGUE, 0);
            load_descriptor(&mut comm, cx, Some(Conversation::Spathi));
            assert!(comm.race_scratch.spathi.is_some());
            assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 1);
            assert_eq!(
                comm.data.definition.conversation_phrases_res,
                Some(c"comm.safeones.dialogue")
            );
            assert_eq!(comm.data.script(), Some(DialogueKind::Spahome));
            let view = comm.comm_data().unwrap();
            assert_eq!(
                view.conversation_phrases_res,
                comm.data.definition.conversation_phrases_res
            );
            assert_eq!(view.alien_text_width, comm.data.definition.alien_text_width);
            assert_eq!(view.script, comm.data.script());
            assert!(comm.display.phrases.is_none());

            cx.world.set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 0);
            cx.world.set_story_state(StoryKey::FOUND_PLUTO_SPATHI, 1);
            load_descriptor(&mut comm, cx, Some(Conversation::Spathi));
            assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 0);
            assert_eq!(
                comm.data.definition.conversation_phrases_res,
                Some(c"comm.spathi.dialogue")
            );
            assert_eq!(comm.data.definition.alien_song_flags & 1, 1);
            assert_eq!(comm.data.script(), Some(DialogueKind::Spathi));

            cx.world.set_story_state(StoryKey::STARBASE_AVAILABLE, 1);
            cx.world.set_story_state(StoryKey::BATTLE_SEGUE, 1);
            load_descriptor(&mut comm, cx, Some(Conversation::Commander));
            assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 0);
            assert_eq!(
                comm.data.definition.conversation_phrases_res,
                Some(c"comm.starbase.dialogue")
            );
            assert_eq!(comm.data.script(), Some(DialogueKind::Starbas));
            assert_eq!(
                comm.comm_data().unwrap().conversation_phrases_res,
                comm.data.definition.conversation_phrases_res
            );
        });
    }

    #[test]
    #[serial_test::serial]
    fn commander_dispatch_reselects_authored_post_effects_when_starbase_availability_changes() {
        crate::comm::with_test_context(|cx| {
            cx.world.story = Some(uqm_engine::world::story::StoryState::new());
            cx.world.set_activity(IN_INTERPLANETARY);
            let mut comm = Comm::new();
            for (available, expected_moonbase, expected_bomb) in [(0, 1, 2), (1, 0, 3), (0, 1, 2)] {
                cx.world
                    .set_story_state(StoryKey::STARBASE_AVAILABLE, available);
                cx.world.set_story_state(StoryKey::MOONBASE_ON_SHIP, 1);
                cx.world.set_story_state(StoryKey::CHMMR_BOMB_STATE, 2);
                cx.world.set_story_state(StoryKey::BATTLE_SEGUE, 1);

                load_descriptor(&mut comm, cx, Some(Conversation::Commander));
                assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 0);
                assert_eq!(cx.world.story_state(StoryKey::MOONBASE_ON_SHIP), 1);
                assert_eq!(cx.world.story_state(StoryKey::CHMMR_BOMB_STATE), 2);

                finish_dialogue(&mut comm, cx);
                assert_eq!(
                    cx.world.story_state(StoryKey::MOONBASE_ON_SHIP),
                    expected_moonbase,
                    "STARBASE_AVAILABLE={available}"
                );
                assert_eq!(
                    cx.world.story_state(StoryKey::CHMMR_BOMB_STATE),
                    expected_bomb,
                    "STARBASE_AVAILABLE={available}"
                );
                assert_eq!(
                    cx.world.story_state(StoryKey::STARBASE_AVAILABLE),
                    available
                );
            }
        });
    }

    #[test]
    #[serial_test::serial]
    fn routed_spathi_peaceful_and_hostile_segues_survive_until_battle_selection() {
        crate::comm::with_test_context(|cx| {
            cx.world.story = Some(uqm_engine::world::story::StoryState::new());
            cx.world.set_activity(IN_INTERPLANETARY);
            cx.world.set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 0);
            cx.world.set_story_state(StoryKey::FOUND_PLUTO_SPATHI, 0);
            let mut comm = Comm::new();

            for (manner, segue, expected_manner, expected_visits) in
                [(3, 0, 3, 5), (0, 1, 1, 0), (3, 0, 3, 5)]
            {
                cx.world.set_story_state(StoryKey::SPATHI_MANNER, manner);
                cx.world.set_story_state(StoryKey::SPATHI_VISITS, 5);
                cx.world.set_story_state(StoryKey::SPATHI_HOME_VISITS, 4);
                cx.world.set_story_state(StoryKey::BATTLE_SEGUE, 1 - segue);

                load_descriptor(&mut comm, cx, Some(Conversation::Spathi));
                assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), segue);
                assert_eq!(
                    comm.data.definition.conversation_phrases_res,
                    Some(c"comm.spathi.dialogue")
                );

                finish_dialogue(&mut comm, cx);
                assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), segue);
                assert_eq!(
                    cx.world.story_state(StoryKey::SPATHI_MANNER),
                    expected_manner
                );
                assert_eq!(
                    cx.world.story_state(StoryKey::SPATHI_VISITS),
                    expected_visits
                );
                assert_eq!(
                    cx.world.story_state(StoryKey::SPATHI_HOME_VISITS),
                    if segue == 1 { 0 } else { 4 }
                );
            }
        });
    }

    #[test]
    fn unhailed_teardown_skips_post_on_abort_or_load_but_always_uninitializes() {
        fn post(_comm: &mut crate::comm::Comm, cx: &mut uqm_engine::battle::Cx<'_>) {
            assert_eq!(
                cx.world.story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE),
                0
            );
            cx.world
                .set_story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE, 1);
        }
        fn uninit(_comm: &mut crate::comm::Comm, cx: &mut uqm_engine::battle::Cx<'_>) {
            assert_eq!(
                cx.world.story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE),
                u32::from(cx.world.activity() & (CHECK_ABORT | CHECK_LOAD) == 0)
            );
            cx.world
                .set_story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE, 2);
        }
        crate::comm::with_test_context(|cx| {
            cx.world.story = Some(uqm_engine::world::story::StoryState::new());
            for flags in [0, CHECK_ABORT, CHECK_LOAD, CHECK_ABORT | CHECK_LOAD] {
                cx.world.set_activity(flags);
                cx.world
                    .set_story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE, 0);
                let mut comm = crate::comm::Comm::new();
                load_descriptor(&mut comm, cx, Some(Conversation::Commander));
                comm.finish_probe.post = Some(post);
                comm.finish_probe.uninit = Some(uninit);
                finish_dialogue(&mut comm, cx);
                assert_eq!(
                    cx.world.story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE),
                    2
                );
                assert_eq!(comm.data.script(), None);
                finish_dialogue(&mut comm, cx);
                assert_eq!(
                    cx.world.story_state(uqm_engine::StoryKey::CHMMR_BOMB_STATE),
                    2
                );
            }
        });
    }

    #[test]
    fn interrupted_starbase_retires_the_script_without_committing_post_effects() {
        crate::comm::with_test_context(|cx| {
            cx.world.story = Some(uqm_engine::world::story::StoryState::new());
            cx.world.set_story_state(StoryKey::STARBASE_AVAILABLE, 1);
            for flag in [CHECK_ABORT, CHECK_LOAD] {
                cx.world.set_activity(IN_INTERPLANETARY);
                cx.world.set_story_state(StoryKey::MOONBASE_ON_SHIP, 1);
                cx.world.set_story_state(StoryKey::CHMMR_BOMB_STATE, 2);
                let mut comm = Comm::new();
                load_descriptor(&mut comm, cx, Some(Conversation::Commander));
                cx.world.set_activity(IN_INTERPLANETARY | flag);
                finish_dialogue(&mut comm, cx);
                assert_eq!(cx.world.story_state(StoryKey::MOONBASE_ON_SHIP), 1);
                assert_eq!(cx.world.story_state(StoryKey::CHMMR_BOMB_STATE), 2);
                assert!(!crate::comm::hail::start_dialogue(&mut comm, cx));
                cx.world.set_activity(IN_INTERPLANETARY);
                finish_dialogue(&mut comm, cx);
                assert_eq!(cx.world.story_state(StoryKey::MOONBASE_ON_SHIP), 1);
                assert_eq!(cx.world.story_state(StoryKey::CHMMR_BOMB_STATE), 2);
            }
        });
    }

    #[test]
    fn surviving_ships_replace_the_encounter_fleet_in_queue_order() {
        let mut world = World::new();
        for (race_id, crew_level, max_crew, max_energy) in [(3, 4, 5, 6), (7, 8, 9, 10)] {
            let mut queue = world.npc_built_ships();
            let id = queue.alloc().unwrap();
            let ship = queue.get_mut(id);
            ship.race_id = race_id;
            ship.crew_level = crew_level;
            ship.max_crew = max_crew;
            ship.max_energy = max_energy;
            queue.put(id);
        }
        let id = world.encounters().alloc().unwrap();
        world.encounters().get_mut(id).flags = 1;
        update_fleet(&mut world, id, 0);
        let record = *world.encounters_ref().get(id);
        assert_eq!(record.num_ships, 2);
        assert_eq!(record.flags, 1 | ENCOUNTER_REFORMING | ONE_SHOT_ENCOUNTER);
        let copied: Vec<_> = record.ship_list[..2]
            .iter()
            .map(|s| (s.race_id, s.crew_level, s.max_crew, s.max_energy))
            .collect();
        assert_eq!(copied, [(3, 4, 5, 6), (7, 8, 9, 10)]);
        world.encounters().get_mut(id).flags = 1;
        world.npc_built_ships().reinit();
        update_fleet(&mut world, id, 1);
        let record = *world.encounters_ref().get(id);
        assert_eq!(record.num_ships, 0);
        assert_eq!(record.flags, 1 | ENCOUNTER_REFORMING);
    }
}
