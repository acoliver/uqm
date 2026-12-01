//! The synchronous fixture driver commits plans before callbacks and resource retirement.

use super::*;
use uqm_modes::battle::context_access::fixture::FixtureOps;
use uqm_modes::battle::process_native::dispatch::invoke;

fn zoom_matches(
    view: usize,
    zoom: i16,
    selected: (usize, u16),
    expected: (usize, u16),
    mipmap: Option<(usize, usize)>,
) -> bool {
    selected == expected
        && selected.0 != 0
        && zoom == [256, 700, 1024][view]
        && (view != 1 || mipmap.is_some_and(|(actual, adjacent)| actual != 0 && actual == adjacent))
}

fn hooks() -> Hooks {
    use uqm_content::ships::races::{
        androsynth_native, chmmr_native, pkunk_native, urquan_native, vux_native,
    };
    Hooks {
        blazer_collision: "ships::races::androsynth_native::blazer_collision",
        satellite: Some(uqm_engine::battle::ElementHook::new(
            "ships::races::chmmr_native::satellite_postprocess",
            chmmr_native::engine::satellite_postprocess,
        )),
        defense: "ships::races::chmmr_native::spawn_point_defense",
        limpets: Some(uqm_engine::battle::ElementHook::new(
            "ships::races::vux_native::spawn_limpets",
            vux_native::engine::spawn_limpets,
        )),
        fighters: Some(uqm_engine::battle::ElementHook::new(
            "ships::races::urquan_native::spawn_fighters",
            urquan_native::engine::spawn_fighters,
        )),
        fighter_preprocess: "ships::races::urquan_native::fighter_preprocess",
        pkunk: Some(uqm_engine::battle::race::ShipHook::new(
            "ships::races::pkunk_native::pkunk_preprocess",
            pkunk_native::engine::pkunk_preprocess,
        )),
        intercept: "ships::races::pkunk_native::intercept_pkunk_death",
        rebirth: "ships::races::pkunk_native::new_pkunk",
        ship_death: Some(uqm_engine::battle::ElementHook::new(
            "battle::tactrans_native::ship_death",
            uqm_modes::battle::tactrans_native::ship_death,
        )),
        star_collision: "battle::hyper_transition::star_collision",
        unhyper: "battle::hyper_transition::unhyper",
    }
}

pub(in crate::automation::melee_fixture) fn execute(
    cx: &mut Cx<'_>,
    operation: Operation<'_>,
    report: &dyn Report,
) -> Result<Option<FixtureRun>, String> {
    let hooks = hooks();
    let run = |cx: &mut Cx<'_>| {
        let (activity, position) = (
            cx.world.activity(),
            SavedPosition {
                slot: 0,
                log_x: cx.world.data.flagship.log_x,
                log_y: cx.world.data.flagship.log_y,
                star: cx.world.selected_star().map(|s| (s.star_pt.x, s.star_pt.y)),
            },
        );
        let task = match admit(operation, activity, position)? {
            Admission::Complete(proof) => return Ok(proof),
            Admission::Task(task) => task,
        };
        let catalog = task
            .needed_species()
            .into_iter()
            .map(|index| {
                let master = uqm_content::ships::catalog::master_in(
                    cx.kernel,
                    uqm_content::ships::catalog::CatalogIndex::new(u16::from(index)),
                )
                .unwrap_or_else(|| panic!("loaded fixture catalog"));
                (index, master.species.id())
            })
            .collect();
        drive(cx, *task, &hooks, &catalog, report)
    };
    run(cx)
}

fn drive(
    cx: &mut Cx<'_>,
    mut task: Task<'_>,
    hooks: &Hooks,
    catalog: &BTreeMap<u8, u32>,
    report: &dyn Report,
) -> Result<Option<FixtureRun>, String> {
    let mut retained: Option<uqm_modes::battle::context_access::fixture::Descriptor> = None;
    let mut retained_owner = None;
    let mut old_scale = 0;
    loop {
        let mut world = borrow_world(cx);
        // Planning owns only copied values; its checkpoint reads the committed context.
        let effects = task.advance(&mut world, hooks, catalog, &|| report.checkpoint(cx));
        world.commit(cx);
        let elements = world.order;
        let ships = world.ship_order;
        let Some(effects) = effects? else {
            break;
        };
        for effect in effects {
            // Planning values are committed and no record borrow crosses any effect.
            let reply = {
                match effect {
                    Effect::RetainDescriptor(owner) => {
                        retained_owner = Some(owner);
                        Reply::None
                    }
                    Effect::Spawn(owner) => {
                        if retained_owner == Some(owner) {
                            retained = Some(cx.detach_descriptor(owner));
                            retained_owner = None;
                        }
                        apply(cx, Effect::Spawn(owner), report)?
                    }
                    Effect::FreeRetained => {
                        cx.kernel.renderer.drain();
                        retained
                            .take()
                            .unwrap_or_else(|| panic!("retained fixture descriptor"))
                            .free(cx.world, cx.kernel.trace());
                        Reply::None
                    }
                    Effect::Reset => {
                        cx.kernel.renderer.drain();
                        uqm_modes::battle::tactrans_native::reset_winner(cx.kernel);
                        cx.b.counters = [7, 7];
                        apply(cx, Effect::Remove(elements.clone()), report)?;
                        for &owner in &ships {
                            cx.detach_descriptor(owner)
                                .free(cx.world, cx.kernel.trace());
                        }
                        Reply::None
                    }
                    Effect::Scale(value) => {
                        old_scale = cx.kernel.configuration.preferences().melee_scale;
                        cx.kernel
                            .configuration
                            .update_preferences(|options| options.melee_scale = value);
                        Reply::None
                    }
                    Effect::RestoreScale => {
                        cx.kernel
                            .configuration
                            .update_preferences(|options| options.melee_scale = old_scale);
                        Reply::None
                    }
                    other => apply(cx, other, report)?,
                }
            };
            task.reply(reply)?;
        }
    }
    assert!(retained.is_none(), "outgoing fixture descriptor retired");
    task.finish()
}

fn borrow_world(cx: &Cx<'_>) -> World {
    let mut world = World::new(
        cx.world.activity(),
        cx.b.counters,
        cx.world
            .selected_star()
            .map(|star| cx.world.identify_star(star)),
    );
    let mut next = cx.elements().head();
    while let Some(id) = next {
        world.order.push(id);
        world.elements.insert(id, cx.fixture_element(id));
        next = cx.elements().succ(id);
    }
    for side in 0..2 {
        for id in cx.queued_ships(side) {
            world.ship_order.push(id);
            world.ships.insert(id, cx.fixture_ship(id));
        }
    }
    world
}

pub(super) enum Reply {
    None,
    Loaded(bool),
    Check(&'static str, bool),
    Captain(FrameSelection),
}

/// Apply one committed plan effect. Handles and callback addresses come from
/// the just-dropped live graph; no borrowed record crosses this call.
fn apply(cx: &mut Cx<'_>, effect: Effect, report: &dyn Report) -> Result<Reply, String> {
    {
        match effect {
            Effect::Redraw(check) => {
                uqm_modes::battle::process_native::engine::update_queue(cx);
                uqm_modes::battle::process_native::engine::draw_queue(cx, false);
                redrawn(cx, check, report);
                return Ok(Reply::None);
            }
            Effect::ClearStar => {
                cx.world.select_star(None);
                return Ok(Reply::None);
            }
            Effect::Remove(_) | Effect::ZoomProof(..) => cx.kernel.renderer.drain(),
            _ => {}
        }
        {
            use uqm_modes::battle::process_native::{
                invoke_collision::invoke_collision, invoke_element::invoke_element,
            };
            match effect {
                Effect::Intersect(id) => cx.init_intersect(id),
                Effect::Charge(id, delta) => {
                    assert!(cx.delta_energy(id, delta), "fixture charged weapon setup")
                }
                Effect::Damage(id, delta) => cx.fixture_damage(id, delta),
                Effect::Crew(id, delta) => {
                    cx.delta_crew(id, delta);
                }
                Effect::Remove(ids) => {
                    for id in ids {
                        uqm_modes::battle::sounds::engine::unlink(cx, id);
                        cx.dispose(id);
                    }
                }
                Effect::Spawn(ship) => return Ok(Reply::Loaded(cx.fixture_spawn(ship))),
                Effect::PhoenixFirst(id) => {
                    uqm_modes::battle::sounds::engine::unlink(cx, id);
                    let head = cx.elements().head();
                    cx.insert_before(id, head);
                }
                Effect::ProbePool => {
                    return Ok(Reply::Check(
                        "allocation-failed",
                        cx.alloc_element().is_none(),
                    ))
                }
                Effect::ProbeRecovery => {
                    let id = cx.alloc_element();
                    if let Some(id) = id {
                        cx.dispose(id);
                    }
                    return Ok(Reply::Check("pool-recovered", id.is_some()));
                }
                Effect::ZoomProof(frames, id, view, index) => {
                    let (selected, expected, mipmap) = cx.zoom_sample(frames, id, view, index);
                    return Ok(Reply::Check(
                        ["trilinear-large", "trilinear-medium", "trilinear-small"][view],
                        zoom_matches(view, cx.b.zoom_out, selected, expected, mipmap),
                    ));
                }
                Effect::Captain(frame) => {
                    return Ok(Reply::Captain(
                        cx.absolute_frame(frame.view(), cx.frame_count(frame.view()) - 4),
                    ))
                }
                Effect::RaceProcess(post, id) => {
                    let ship = cx.owner(id);
                    cx.invoke_ship_process(ship, post);
                }
                Effect::NativeShip(callback, id) => {
                    let ship = cx.owner(id);
                    invoke(cx, callback.id, Some(ship.slot_key()), |cx| {
                        callback.call(cx, ship)
                    });
                }
                Effect::Weapon(id) => uqm_modes::battle::ship_native::ship_postprocess(cx, id),
                Effect::Death(id) => {
                    let hook = cx
                        .element(id)
                        .death
                        .ok_or("fixture ship has no production death callback")?;
                    invoke_element(cx, hook, id);
                }
                Effect::Invoke(hook, id) => invoke_element(
                    cx,
                    hook.ok_or("fixture is missing its production callback")?,
                    id,
                ),
                Effect::Collide(a, b) => {
                    let hook = cx
                        .element(a)
                        .collide
                        .ok_or("fixture projectile has no collision callback")?;
                    let point = |p: Point| Point {
                        x: p.x >> ONE_SHIFT,
                        y: p.y >> ONE_SHIFT,
                    };
                    let mut pa = point(cx.element(a).next.location);
                    let mut pb = point(cx.element(b).next.location);
                    invoke_collision(cx, hook, a, &mut pa, b, &mut pb);
                }
                Effect::Think(active) => {
                    for (id, crew) in active {
                        let ship = cx.owner(id);
                        cx.fixture_think(ship, crew);
                    }
                }
                Effect::Intelligence(id, concerns) => {
                    cx.fixture_intelligence(id, concerns);
                }
                _ => unreachable!(),
            }
            Ok(Reply::None)
        }
    }
}

/// A production redraw is a battle frame; `check` also takes a checkpoint.
fn redrawn(cx: &Cx<'_>, check: bool, report: &dyn Report) {
    report.battle_frame();
    if check {
        report.checkpoint(cx);
    }
}

pub(super) fn loaded(reply: Reply) -> Result<(), String> {
    match reply {
        Reply::None | Reply::Loaded(true) => Ok(()),
        Reply::Loaded(false) => Err("production fixture ship load failed".into()),
        _ => panic!("unexpected production corpus reply"),
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::zoom_matches;

    #[test]
    fn configuration_borrows_its_menu_and_world_without_publication() {
        use uqm_engine::{
            battle::{Battle, Cx},
            Game,
        };
        use uqm_modes::supermelee::{
            session::{MeleeSession, MenuPhase},
            types::MeleeShip,
        };
        let mut game = Game::new();
        let mut battle = Battle::new();
        let cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let catalog = (0..25)
            .map(|index| uqm_content::ships::catalog::ShipChoice {
                cost: index + 1,
                icon: uqm_engine::battle::frames::FrameSelection::ABSENT,
                melee_icon: uqm_engine::battle::frames::FrameSelection::ABSENT,
            })
            .collect();
        let mut menu = MeleeSession::new(cx.world.activity_control(), catalog);
        let other = MeleeSession::new(cx.world.activity_control(), vec![]);
        let mut request = super::MeleeSetupRequest {
            ships: [[255; 7]; 2],
            cyborg: true,
        };
        request.ships[0][0] = 0;
        request.ships[0][1] = 1;
        request.ships[1][0] = 24;
        let expected = request.clone();
        menu.configure_fleets(
            &mut cx.kernel.player_control,
            cx.world.activity() & super::IN_BATTLE != 0,
            request.ships,
            request.cyborg,
        )
        .unwrap();
        assert_eq!(request, expected);
        assert_eq!(cx.kernel.player_control, [66; 2]);
        assert_eq!(menu.melee_option, 4);
        assert_eq!(menu.phase, MenuPhase::Menu);
        assert_eq!(menu.melee_setup.teams[0].ships[0] as u8, 24);
        assert_eq!(menu.melee_setup.teams[1].ships[0] as u8, 0);
        assert_eq!(menu.melee_setup.teams[1].ships[1] as u8, 1);
        assert!(menu.melee_setup.teams.iter().all(|team| team.ships[7..]
            .iter()
            .all(|ship| *ship == MeleeShip::MeleeNone)));
        assert_eq!(menu.melee_setup.fleet_value, [25, 3]);
        assert_eq!(other.melee_option, 0);
        assert!(other
            .melee_setup
            .teams
            .iter()
            .all(|team| team.ships.iter().all(|ship| *ship == MeleeShip::MeleeNone)));
        menu.melee_started = 1;
        assert!(menu
            .configure_fleets(&mut cx.kernel.player_control, false, request.ships, false)
            .is_err());
        menu.melee_started = 0;
        assert!(menu
            .configure_fleets(&mut cx.kernel.player_control, true, request.ships, false)
            .is_err());
        assert_eq!(cx.kernel.player_control, [66; 2]);
        menu.configure_fleets(&mut cx.kernel.player_control, false, request.ships, false)
            .unwrap();
        assert_eq!(cx.kernel.player_control, [17; 2]);
        menu.configure_fleets(&mut cx.kernel.player_control, false, request.ships, true)
            .unwrap();
        let teams = menu.melee_setup.teams.clone();
        request.ships[0][0] = 99;
        request.cyborg = false;
        assert!(menu
            .configure_fleets(
                &mut cx.kernel.player_control,
                cx.world.activity() & super::IN_BATTLE != 0,
                request.ships,
                request.cyborg
            )
            .is_err());
        assert_eq!(menu.melee_setup.teams, teams);
        assert_eq!(cx.kernel.player_control, [66; 2]);
    }

    #[test]
    fn a_receipt_requires_all_three_zoom_checkpoints() {
        use crate::automation::melee_fixture::{FixtureName, FixtureRun};
        let mut proof = FixtureRun::new(FixtureName::FrameSets);
        proof.steps = 3;
        for check in [
            "orphan-weapon",
            "same-species-entry",
            "arilou-threat",
            "blast-teardown",
            "trilinear-large",
            "trilinear-small",
        ] {
            proof.require(true, check).unwrap();
        }
        assert!(proof.verify().is_err());
        proof.require(true, "trilinear-medium").unwrap();
        assert!(proof.verify().is_ok());
    }

    #[test]
    fn every_checkpoint_requires_its_exact_view_and_animation_index() {
        for (view, zoom) in [256, 700, 1024].into_iter().enumerate() {
            let expected = (10 + view, 5);
            let mipmap = (view == 1).then_some((99, 99));
            assert!(zoom_matches(view, zoom, expected, expected, mipmap));
            assert!(!zoom_matches(view, zoom, (expected.0, 6), expected, mipmap));
            assert!(!zoom_matches(view, zoom + 1, expected, expected, mipmap));
            if view != 0 {
                assert!(
                    !zoom_matches(view, zoom, (10, 5), expected, mipmap),
                    "constant view zero must fail"
                );
            }
        }
    }

    #[test]
    fn fractional_checkpoint_requires_the_adjacent_mipmap_binding() {
        for mipmap in [None, Some((0, 0)), Some((98, 99))] {
            assert!(!zoom_matches(1, 700, (11, 5), (11, 5), mipmap));
        }
        assert!(zoom_matches(1, 700, (11, 5), (11, 5), Some((99, 99))));
    }
}
