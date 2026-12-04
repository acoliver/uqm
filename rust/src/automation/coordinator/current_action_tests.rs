use super::*;
use crate::automation::{
    parse_script,
    script::{
        CollectPlanetMineralsStep, FightBattleStep, NavigateToHyperspaceStep, NavigateToMoonStep,
        NavigateToOrbitStep, NavigateToPlanetStep, PatrolPolicy, TurnDirection, TurnFlagshipStep,
        WaitForBattleShipLossStep,
    },
    star_flight::{FlyToStarStep, StarTarget},
    story_actions::{CollectEnergyNodeStep, Device, UseDeviceStep},
    validate_script,
};
use uqm_modes::planet_side::cargo::ElementCategory;

const MAX_TICKS: u64 = 10;

#[test]
fn dedicated_actions_expose_their_controllers() {
    let turn = Action::TurnFlagship(TurnFlagshipStep {
        direction: TurnDirection::Right,
        facings: 1,
        max_ticks: MAX_TICKS,
    });
    let minerals = Action::CollectPlanetMinerals(CollectPlanetMineralsStep {
        category: ElementCategory::Radioactive,
        minimum_units: 1,
        max_ticks: MAX_TICKS,
    });
    let battle = FightBattleStep {
        max_ticks: MAX_TICKS,
    };
    let loss = Action::WaitForBattleShipLoss(WaitForBattleShipLossStep {
        minimum_ships: 1,
        max_ticks: MAX_TICKS,
    });
    let device = Action::UseDevice(UseDeviceStep {
        device: Device::PortalSpawner,
        max_ticks: MAX_TICKS,
    });
    let energy = Action::CollectEnergyNode(CollectEnergyNodeStep {
        max_ticks: MAX_TICKS,
    });

    CurrentAction::new(Some(&turn)).flagship_turn();
    CurrentAction::new(Some(&minerals)).planet_minerals();
    CurrentAction::new(Some(&Action::FightBattle(battle))).battle_fight();
    CurrentAction::new(Some(&loss)).battle_loss();
    CurrentAction::new(Some(&device)).device();
    CurrentAction::new(Some(&energy)).energy();
    CurrentAction::new(Some(&Action::FightEncounter(battle))).fleet_fight();
    CurrentAction::new(Some(&Action::RetreatEncounter(battle))).fleet_retreat();
}

#[test]
fn steps_without_controllers_are_plain() {
    assert!(matches!(
        CurrentAction::new(Some(&Action::Finish)),
        CurrentAction::Plain
    ));
    assert!(matches!(CurrentAction::new(None), CurrentAction::Plain));
}

fn assert_encounter(current: &mut CurrentAction, retreats: bool) {
    if retreats {
        current.fleet_retreat();
    } else {
        current.fleet_fight();
    }
    assert!(!*current.encounter_active());
    *current.encounter_active() = true;
    assert!(*current.encounter_active());
}

#[test]
fn star_flight_exposes_flight_and_the_configured_encounter_controller() {
    for retreat_encounters in [false, true] {
        let flight = Action::FlyToStar(FlyToStarStep {
            target: StarTarget::SOL,
            max_ticks: MAX_TICKS,
            retreat_encounters,
            encounter_response: None,
        });
        let mut current = CurrentAction::new(Some(&flight));
        current.star_flight();
        assert_encounter(&mut current, retreat_encounters);
    }
}

fn hyperspace(retreat_encounters: bool) -> Action {
    Action::NavigateToHyperspace(NavigateToHyperspaceStep {
        max_ticks: MAX_TICKS,
        retreat_encounters,
        encounter_response: None,
    })
}

#[test]
fn hyperspace_and_moon_transit_expose_their_encounter_controllers() {
    for retreats in [false, true] {
        assert_encounter(
            &mut CurrentAction::new(Some(&hyperspace(retreats))),
            retreats,
        );
    }

    let moon = Action::NavigateToMoon(NavigateToMoonStep {
        planet: 2,
        moon: 0,
        max_ticks: MAX_TICKS,
        encounter_response: None,
    });
    assert_encounter(&mut CurrentAction::new(Some(&moon)), false);
}

#[test]
fn planet_and_orbit_transit_select_retreat_only_for_retreat_policy() {
    for (patrol_policy, retreats) in [
        (PatrolPolicy::Retreat, true),
        (PatrolPolicy::Fight, false),
        (PatrolPolicy::Stop, false),
    ] {
        let planet = Action::NavigateToPlanet(NavigateToPlanetStep {
            planet: 2,
            max_ticks: MAX_TICKS,
            encounter_response: None,
            patrol_policy,
        });
        let orbit = Action::NavigateToOrbit(NavigateToOrbitStep {
            planet: 2,
            max_ticks: MAX_TICKS,
            stop_at_encounter: false,
            encounter_response: None,
            patrol_policy,
        });
        assert_encounter(&mut CurrentAction::new(Some(&planet)), retreats);
        assert_encounter(&mut CurrentAction::new(Some(&orbit)), retreats);
    }
}

#[test]
#[should_panic(expected = "encounter controller outside flight or transit")]
fn encounter_activity_requires_flight_or_transit() {
    CurrentAction::Plain.encounter_active();
}

#[test]
#[should_panic(expected = "fight requested for retreat encounter")]
fn retreat_transit_rejects_fighting() {
    CurrentAction::new(Some(&hyperspace(true))).fleet_fight();
}

#[test]
#[should_panic(expected = "retreat requested for fight encounter")]
fn fight_transit_rejects_retreating() {
    CurrentAction::new(Some(&hyperspace(false))).fleet_retreat();
}

#[test]
#[should_panic(expected = "fight controller outside its action")]
fn plain_action_rejects_fleet_fight() {
    CurrentAction::Plain.fleet_fight();
}

#[test]
#[should_panic(expected = "retreat controller outside its action")]
fn plain_action_rejects_fleet_retreat() {
    CurrentAction::Plain.fleet_retreat();
}

#[test]
#[should_panic(expected = "flagship_turn controller outside its action")]
fn plain_action_rejects_flagship_turn() {
    CurrentAction::Plain.flagship_turn();
}

#[test]
#[should_panic(expected = "planet_minerals controller outside its action")]
fn plain_action_rejects_planet_minerals() {
    CurrentAction::Plain.planet_minerals();
}

#[test]
#[should_panic(expected = "battle_fight controller outside its action")]
fn plain_action_rejects_battle_fight() {
    CurrentAction::Plain.battle_fight();
}

#[test]
#[should_panic(expected = "battle_loss controller outside its action")]
fn plain_action_rejects_battle_loss() {
    CurrentAction::Plain.battle_loss();
}

#[test]
#[should_panic(expected = "device controller outside its action")]
fn plain_action_rejects_device() {
    CurrentAction::Plain.device();
}

#[test]
#[should_panic(expected = "energy controller outside its action")]
fn plain_action_rejects_energy() {
    CurrentAction::Plain.energy();
}

#[test]
#[should_panic(expected = "star_flight controller outside its action")]
fn transit_rejects_star_flight() {
    CurrentAction::new(Some(&hyperspace(false))).star_flight();
}

#[test]
fn accepting_state_rebuilds_the_controller_only_when_the_step_index_changes() {
    let source = br#"{
        "version": 1,
        "name": "current-action-ownership",
        "steps": [
            {"action": "navigate_to_hyperspace", "max_ticks": 10, "retreat_encounters": true},
            {"action": "navigate_to_hyperspace", "max_ticks": 10, "retreat_encounters": true},
            {"action": "finish"}
        ],
        "budgets": {"max_input_ticks": 100, "max_presentations": 100, "max_wallclock_seconds": 60}
    }"#;
    let script = validate_script(parse_script(source, "test.json").unwrap(), "test.json").unwrap();
    let output = tempfile::tempdir().unwrap();
    let game = uqm_engine::Game::new();
    let observer = AutomationObserver::init_with_native_checkpoints(
        script,
        output.path().into(),
        None,
        game.world.activity_control(),
        Default::default(),
        Default::default(),
    );
    let mut inner = observer.inner.lock();
    *inner.current.encounter_active() = true;

    let same_step = SchedulerState {
        phase: ActionPhase::Navigating { remaining: 9 },
        state_version: inner.sched_state.state_version + 1,
        ..inner.sched_state
    };
    observer.accept_state(&mut inner, same_step);
    assert_eq!(inner.sched_state, same_step);
    assert!(*inner.current.encounter_active());

    let next_step = SchedulerState {
        step_index: 1,
        ..same_step
    };
    observer.accept_state(&mut inner, next_step);
    assert_eq!(inner.sched_state, next_step);
    assert_encounter(&mut inner.current, true);

    observer.accept_state(
        &mut inner,
        SchedulerState {
            step_index: 2,
            ..next_step
        },
    );
    assert!(matches!(inner.current, CurrentAction::Plain));
}
