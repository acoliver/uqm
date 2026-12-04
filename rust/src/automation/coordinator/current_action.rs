//! Controllers that exist only for the accepted scheduler step.

use super::*;
use crate::automation::{
    battle_fight::BattleFightTracker,
    battle_outcome::BattleLossTracker,
    flagship_turn::FlagshipTurnTracker,
    fleet_fight::{FleetFight, FleetRetreat},
    planet_minerals::PlanetMineralsTracker,
    samatra,
    star_flight::StarFlight,
    story_actions::{DeviceTracker, EnergyTracker},
};

pub(super) enum CurrentAction {
    Plain,
    Turn(FlagshipTurnTracker),
    Minerals(PlanetMineralsTracker),
    Battle(BattleFightTracker),
    Loss(BattleLossTracker),
    Device(DeviceTracker),
    Energy(EnergyTracker),
    Samatra(samatra::Controller),
    Fight(FleetFight),
    Retreat(FleetRetreat),
    Transit(Encounter),
    Flight {
        flight: StarFlight,
        encounter: Encounter,
    },
}

pub(super) struct Encounter {
    active: bool,
    controller: EncounterController,
}

enum EncounterController {
    Fight(FleetFight),
    Retreat(FleetRetreat),
}

impl Encounter {
    fn new(retreat: bool) -> Self {
        let controller = if retreat {
            EncounterController::Retreat(FleetRetreat::default())
        } else {
            EncounterController::Fight(FleetFight::default())
        };
        Self {
            active: false,
            controller,
        }
    }
}

impl CurrentAction {
    pub(super) fn new(action: Option<&Action>) -> Self {
        use crate::automation::script::PatrolPolicy;
        match action {
            Some(Action::TurnFlagship(_)) => Self::Turn(Default::default()),
            Some(Action::CollectPlanetMinerals(_)) => Self::Minerals(Default::default()),
            Some(Action::FightBattle(_)) => Self::Battle(Default::default()),
            Some(Action::WaitForBattleShipLoss(_)) => Self::Loss(Default::default()),
            Some(Action::UseDevice(_)) => Self::Device(Default::default()),
            Some(Action::CollectEnergyNode(_)) => Self::Energy(Default::default()),
            Some(Action::FightSamatra(_)) => Self::Samatra(Default::default()),
            Some(Action::FightEncounter(_)) => Self::Fight(Default::default()),
            Some(Action::RetreatEncounter(_)) => Self::Retreat(Default::default()),
            Some(Action::FlyToStar(step)) => Self::Flight {
                flight: StarFlight::default(),
                encounter: Encounter::new(step.retreat_encounters),
            },
            Some(Action::NavigateToHyperspace(step)) => {
                Self::Transit(Encounter::new(step.retreat_encounters))
            }
            Some(Action::NavigateToMoon(_)) => Self::Transit(Encounter::new(false)),
            Some(Action::NavigateToPlanet(step)) => {
                Self::Transit(Encounter::new(step.patrol_policy == PatrolPolicy::Retreat))
            }
            Some(Action::NavigateToOrbit(step)) => {
                Self::Transit(Encounter::new(step.patrol_policy == PatrolPolicy::Retreat))
            }
            _ => Self::Plain,
        }
    }

    fn encounter(&mut self) -> &mut Encounter {
        match self {
            Self::Flight { encounter, .. } | Self::Transit(encounter) => encounter,
            _ => panic!("encounter controller outside flight or transit"),
        }
    }

    pub(super) fn encounter_active(&mut self) -> &mut bool {
        &mut self.encounter().active
    }

    pub(super) fn fleet_fight(&mut self) -> &mut FleetFight {
        match self {
            Self::Fight(state) => state,
            Self::Flight { encounter, .. } | Self::Transit(encounter) => match &mut encounter
                .controller
            {
                EncounterController::Fight(state) => state,
                EncounterController::Retreat(_) => panic!("fight requested for retreat encounter"),
            },
            _ => panic!("fight controller outside its action"),
        }
    }

    pub(super) fn fleet_retreat(&mut self) -> &mut FleetRetreat {
        match self {
            Self::Retreat(state) => state,
            Self::Flight { encounter, .. } | Self::Transit(encounter) => match &mut encounter
                .controller
            {
                EncounterController::Retreat(state) => state,
                EncounterController::Fight(_) => panic!("retreat requested for fight encounter"),
            },
            _ => panic!("retreat controller outside its action"),
        }
    }

    pub(super) fn flagship_turn(&mut self) -> &mut FlagshipTurnTracker {
        let Self::Turn(state) = self else {
            panic!("flagship_turn controller outside its action");
        };
        state
    }

    pub(super) fn planet_minerals(&mut self) -> &mut PlanetMineralsTracker {
        let Self::Minerals(state) = self else {
            panic!("planet_minerals controller outside its action");
        };
        state
    }

    pub(super) fn battle_fight(&mut self) -> &mut BattleFightTracker {
        let Self::Battle(state) = self else {
            panic!("battle_fight controller outside its action");
        };
        state
    }

    pub(super) fn battle_loss(&mut self) -> &mut BattleLossTracker {
        let Self::Loss(state) = self else {
            panic!("battle_loss controller outside its action");
        };
        state
    }

    pub(super) fn device(&mut self) -> &mut DeviceTracker {
        let Self::Device(state) = self else {
            panic!("device controller outside its action");
        };
        state
    }

    pub(super) fn energy(&mut self) -> &mut EnergyTracker {
        let Self::Energy(state) = self else {
            panic!("energy controller outside its action");
        };
        state
    }

    pub(super) fn samatra(&mut self) -> &mut samatra::Controller {
        let Self::Samatra(state) = self else {
            panic!("samatra controller outside its action");
        };
        state
    }

    pub(super) fn star_flight(&mut self) -> &mut StarFlight {
        let Self::Flight { flight: state, .. } = self else {
            panic!("star_flight controller outside its action");
        };
        state
    }
}

impl AutomationObserver {
    pub(super) fn enter_current_action(&self, inner: &mut CoordInner, previous: SchedulerState) {
        if previous.step_index != inner.sched_state.step_index {
            inner.current = CurrentAction::new(self.actions.get(inner.sched_state.step_index));
        }
    }

    pub(super) fn accept_state(&self, inner: &mut CoordInner, next: SchedulerState) {
        let previous = std::mem::replace(&mut inner.sched_state, next);
        self.enter_current_action(inner, previous);
    }
}
