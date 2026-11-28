use crate::comm::host::Host;
use crate::comm::races::{alliance::AllianceApi, encounter::EncounterApi};
use crate::comm::Comm;
use uqm_engine::species::ship::{YEHAT_REBEL_SHIP, YEHAT_SHIP};
use uqm_engine::{
    battle::{Battle, Cx},
    clock::ARILOU_UMGAH_CHECK,
    StoryKey,
};

#[test]
#[serial_test::serial]
fn clock_adapters_schedule_and_dispatch_on_the_supplied_campaign() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::clock_adapters_schedule_and_dispatch_on_the_supplied_campaign"
    )) {
        return;
    }
    let mut game = crate::test_support::native_game();
    let display =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    game.world.story = Some(uqm_engine::world::story::StoryState::new());
    game.world.clock.init();
    for _ in 0..=YEHAT_REBEL_SHIP {
        let mut fleets = game.world.avail_races();
        let id = fleets.alloc().unwrap();
        fleets.put(id);
    }
    let royal = game
        .world
        .avail_races_ref()
        .at(YEHAT_SHIP as usize)
        .unwrap();
    game.world.avail_races().get_mut(royal).actual_strength = 100;
    let mut comm = Comm::new();
    let mut battle = Battle::new();
    {
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        // SAFETY: this fixture owns initialized display resources and exclusive campaign loans.
        let shofixt = crate::comm::lifecycle::session(
            &mut comm,
            &mut cx,
            crate::comm::lifecycle::DialogueKind::Shofixt,
        );
        assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 0);
        assert!(std::ptr::fn_addr_eq(
            shofixt.init_encounter_func.unwrap(),
            super::shofixt::intro as fn(&mut Comm, &mut Cx<'_>)
        ));
        assert!(shofixt.post_encounter_func.is_some());
        assert!(shofixt.uninit_encounter_func.is_some());
        // SAFETY: the same retained display and exclusive loans remain live.
        let yehat = crate::comm::lifecycle::session(
            &mut comm,
            &mut cx,
            crate::comm::lifecycle::DialogueKind::Yehat,
        );
        assert_eq!(cx.world.story_state(StoryKey::BATTLE_SEGUE), 1);
        assert!(std::ptr::fn_addr_eq(
            yehat.init_encounter_func.unwrap(),
            super::yehat::intro as fn(&mut Comm, &mut Cx<'_>)
        ));
        assert!(yehat.post_encounter_func.is_some());
        assert!(yehat.uninit_encounter_func.is_some());
        {
            let mut script = Host::new(&mut comm, &mut cx, |_: ()| panic!("response callback"));
            script.event(1, 0, 0, 0, ARILOU_UMGAH_CHECK as u8);
            script.advance_ilwrath();
        }
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
        assert_eq!(cx.world.clock.events_ref().count(), 0);
        {
            use crate::comm::races::shofixt::{api::ShofixtApi, Handler};
            let mut script =
                Host::new(&mut comm, &mut cx, |_: Handler| panic!("response callback"));
            script.schedule_return();
        }
        let events = cx.world.clock.events_ref();
        let event = events.get(events.head().unwrap());
        assert_eq!(
            (
                event.year_index,
                event.month_index,
                event.day_index,
                event.func_index
            ),
            (2155, 4, 17, 8)
        );
        {
            use crate::comm::races::yehat::{api::YehatApi, Handler};
            let mut script =
                Host::new(&mut comm, &mut cx, |_: Handler| panic!("response callback"));
            script.schedule_rebel_event();
        }
        let fleets = cx.world.avail_races_ref();
        let rebel = fleets.get(fleets.at(YEHAT_REBEL_SHIP as usize).unwrap());
        assert_eq!(fleets.get(royal).actual_strength, 66);
        assert_eq!(
            (rebel.actual_strength, rebel.loc.x, rebel.loc.y),
            (66, 5150, 0)
        );
        assert_eq!(cx.world.clock.events_ref().count(), 1);
        assert_eq!(cx.world.random.seed(), rng_before, "adapter RNG");
    }
    drop(comm);
    display.finish(game);
}
