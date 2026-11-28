#![forbid(unsafe_code)]
use std::cell::RefCell;
use uqm_engine::{battle::Battle, battle::Cx, observe::Io, observe::Unobserved, Game, StoryKey};
use uqm_modes::planets::c_api::{built_ship_count, built_ship_queue_has_ships};
use uqm_modes::planets::generate::special::Story;
use uqm_modes::planets::solarsys::site::Site;

#[test]
fn orbital_story_and_queue_hosts_share_the_caller_owner() {
    let mut game = Game::new();
    game.world.story = Some(uqm_engine::state::game_state::StoryState::new());
    let mut battle = Battle::new();
    let owner = RefCell::new(Cx::new(
        &mut battle,
        &mut game.world,
        &mut game.kernel,
        uqm_engine::math::random,
    ));
    let mut observer = Unobserved;
    let io = RefCell::new(Io {
        observer: &mut observer,
    });
    let mut pickup = uqm_modes::planet_side::special_effects::PickupContext::NoLander;
    {
        let mut context = owner.borrow_mut();
        let mut observe = io.borrow_mut();
        let mut story = Site::new(
            &mut context,
            &mut observe,
            uqm_engine::StarId(0),
            0,
            false,
            &mut pickup,
            None,
        );
        story.set_flag(StoryKey::YEHAT_CIVIL_WAR, 1);
        story.set_word(StoryKey::URQUAN_PROBE_GRPOFFS0.word(), 0x12345678);
    }
    {
        let mut context = owner.borrow_mut();
        let mut observe = io.borrow_mut();
        let host = Site::new(
            &mut context,
            &mut observe,
            uqm_engine::StarId(0),
            0,
            false,
            &mut pickup,
            None,
        );
        assert_eq!(host.flag(StoryKey::YEHAT_CIVIL_WAR), 1);
        assert_eq!(
            host.word(StoryKey::URQUAN_PROBE_GRPOFFS0.word()),
            0x12345678
        );
    }
    {
        let mut cx = owner.borrow_mut();
        let mut groups = cx.world.ip_groups();
        let id = groups.alloc().unwrap();
        groups.put(id);
    }
    let npc = {
        let mut cx = owner.borrow_mut();
        let mut ships = cx.world.npc_built_ships();
        let id = ships.alloc().unwrap();
        ships.put(id);
        id
    };
    assert_eq!(built_ship_count(owner.borrow().world), 1);
    assert!(built_ship_queue_has_ships(owner.borrow().world));
    owner.borrow_mut().world.npc_built_ships().reinit();
    owner.borrow_mut().world.ip_groups().reinit();
    let cx = owner.borrow();
    assert!(!cx.world.npc_built_ships_ref().contains(npc));
    assert!(cx.world.ip_groups_ref().head().is_none());
    assert_eq!(built_ship_count(cx.world), 0);
    assert!(!built_ship_queue_has_ships(cx.world));
}
