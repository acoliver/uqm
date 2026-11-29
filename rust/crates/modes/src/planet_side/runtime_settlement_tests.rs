use super::*;
use crate::planet_side::{
    cargo::MineralCargo,
    model::{CrewCount, LanderUpgrades, SurfacePoint},
    simulation::LanderState,
    trip_debit::TripDebit,
};
use std::{cell::RefCell, rc::Rc};

struct Input;
impl PlanetSideInput for Input {
    fn poll(&mut self) -> Result<FrameInput, AdapterError> {
        panic!("terminal animation must not poll input")
    }
}
struct Collision;
impl PlanetSideCollision for Collision {
    fn contacts(
        &mut self,
        _: &LanderState,
        _: &mut uqm_engine::math::RandomContext,
    ) -> Result<Vec<CollisionContact>, AdapterError> {
        panic!("terminal animation must not resolve contacts")
    }
}
struct Graphics(bool);
impl PlanetSideGraphics for Graphics {
    fn render(
        &mut self,
        _cx: &mut uqm_engine::battle::Cx<'_>,
        _: &RenderSnapshot,
    ) -> Result<(), AdapterError> {
        if self.0 {
            Err(AdapterError::new("final_render"))
        } else {
            Ok(())
        }
    }
}
struct Audio;
impl PlanetSideAudio for Audio {
    fn play(&mut self, _: &uqm_engine::World, _: SoundCue) -> Result<(), AdapterError> {
        panic!("terminal animation must not replay sounds")
    }
}
struct Clock(bool);
impl PlanetSideClock for Clock {
    fn now(&self) -> Tick {
        Tick(0)
    }
    fn sleep_until(
        &mut self,
        _io: &mut uqm_engine::observe::Io<'_>,
        _: Tick,
    ) -> Result<(), AdapterError> {
        if self.0 {
            Err(AdapterError::new("final_sleep"))
        } else {
            Ok(())
        }
    }
}
struct Ship(Rc<RefCell<Vec<ShipDelta>>>);
impl ShipStatusPort for Ship {
    fn apply(
        &mut self,
        _cx: &mut uqm_engine::battle::Cx<'_>,
        delta: &ShipDelta,
    ) -> Result<(), AdapterError> {
        self.0.borrow_mut().push(delta.clone());
        Ok(())
    }
}

#[test]
#[serial_test::serial]
fn final_device_errors_cannot_refund_or_apply_a_terminal_delta_twice() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut game = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    for (destroyed, render_fails, sleep_fails, error) in [
        (false, false, true, "final_sleep"),
        (true, true, false, "final_render"),
        (true, false, true, "final_sleep"),
    ] {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let debit = ShipDelta {
            crew: -12,
            ..Default::default()
        };
        let mut debit_guard = TripDebit::begin(&mut cx, Ship(changes.clone()), &debit).unwrap();
        let (cx, ship) = debit_guard.lend();
        let mut session = PlanetSideSession::new(
            LanderState::new(
                SurfacePoint::default(),
                0,
                CrewCount::new(if destroyed { 0 } else { 9 }),
                LanderUpgrades::default(),
            ),
            MineralCargo::new(100, 0, false),
        );
        session.minerals.collect(2, 3);
        session.biological.collect(4);
        session.phase = if destroyed {
            SessionPhase::Explosion
        } else {
            SessionPhase::Return
        };
        let frames = if destroyed {
            crate::planet_side::lifecycle::EXPLOSION_TOTAL_FRAMES
        } else {
            1
        };
        for _ in 1..frames {
            session.animation.advance(frames);
        }
        {
            let mut adapters = RuntimeAdapters {
                input: Input,
                collision: Collision,
                graphics: Graphics(render_fails),
                audio: Audio,
                clock: Clock(sleep_fails),
                ship,
            };
            assert_eq!(
                run_frame(cx, io, &mut session, &mut adapters, 24),
                Err(RuntimeError::Adapter(AdapterError::new(error)))
            );
            assert_eq!(session.phase, SessionPhase::Complete);
        }
        drop(debit_guard);
        let expected = if destroyed {
            ShipDelta {
                landers: -1,
                ..Default::default()
            }
        } else {
            let mut delta = ShipDelta {
                crew: 9,
                element_mass: 3,
                biological_mass: 4,
                ..Default::default()
            };
            delta.element_amounts[2] = 3;
            delta
        };
        assert_eq!(
            changes.borrow().as_slice(),
            [debit, expected],
            "{error} destroyed={destroyed}"
        );
    }
}
