use super::*;
use crate::planet_side::cargo::MineralCargo;
use crate::planet_side::creatures::CreatureDanger;
use crate::planet_side::model::{CrewCount, LanderUpgrades, SurfacePoint};
use crate::planet_side::simulation::LanderState;

struct Input(FrameInput);
impl PlanetSideInput for Input {
    fn poll(&mut self) -> Result<FrameInput, AdapterError> {
        Ok(self.0)
    }
}

struct Collisions(Vec<(LanderCollision, CollisionRolls)>);
impl PlanetSideCollision for Collisions {
    fn contacts(&mut self, _lander: &LanderState) -> Result<Vec<CollisionContact>, AdapterError> {
        Ok(std::mem::take(&mut self.0)
            .into_iter()
            .map(|(collision, rolls)| CollisionContact {
                entity: None,
                collision,
                rolls,
            })
            .collect())
    }
}

struct EffectCollision(SpecialPickupEffects);
impl PlanetSideCollision for EffectCollision {
    fn contacts(&mut self, _lander: &LanderState) -> Result<Vec<CollisionContact>, AdapterError> {
        Ok(vec![CollisionContact {
            entity: None,
            collision: LanderCollision::Energy { node: 0 },
            rolls: CollisionRolls::default(),
        }])
    }

    fn commit(
        &mut self,
        _cx: &mut Cx<'_>,
        _io: &mut Io<'_>,
        _contact: CollisionContact,
        _outcome: &CollisionOutcome,
        _crew: u8,
    ) -> Result<SpecialPickupEffects, AdapterError> {
        Ok(self.0)
    }
}
#[derive(Default)]
struct Graphics(Vec<RenderSnapshot>);
impl PlanetSideGraphics for Graphics {
    fn render(
        &mut self,
        _cx: &mut uqm_engine::battle::Cx<'_>,
        snapshot: &RenderSnapshot,
    ) -> Result<(), AdapterError> {
        self.0.push(snapshot.clone());
        Ok(())
    }
}

#[derive(Default)]
struct Audio(Vec<SoundCue>);
impl PlanetSideAudio for Audio {
    fn play(&mut self, _world: &uqm_engine::World, cue: SoundCue) -> Result<(), AdapterError> {
        self.0.push(cue);
        Ok(())
    }
}

#[derive(Default)]
struct Clock {
    now: Tick,
    slept: Vec<Tick>,
}
impl PlanetSideClock for Clock {
    fn now(&self) -> Tick {
        self.now
    }

    fn sleep_until(
        &mut self,
        _io: &mut uqm_engine::observe::Io<'_>,
        deadline: Tick,
    ) -> Result<(), AdapterError> {
        self.slept.push(deadline);
        self.now = deadline;
        Ok(())
    }
}

#[derive(Default)]
struct Ship(Vec<ShipDelta>);
impl ShipStatusPort for Ship {
    fn apply(
        &mut self,
        _cx: &mut uqm_engine::battle::Cx<'_>,
        delta: &ShipDelta,
    ) -> Result<(), AdapterError> {
        self.0.push(delta.clone());
        Ok(())
    }
}

fn session() -> PlanetSideSession {
    let mut session = PlanetSideSession::new(
        LanderState::new(
            SurfacePoint::default(),
            0,
            CrewCount::new(12),
            LanderUpgrades::default(),
        ),
        MineralCargo::new(100, 0, false),
    );
    session.phase = SessionPhase::Active;
    session
}

#[test]
#[serial_test::serial]
fn frame_releases_retained_context_between_audio_and_provider_calls() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    struct RetainedGraphics<'a> {
        events: &'a std::cell::RefCell<Vec<&'static str>>,
    }
    impl PlanetSideGraphics for RetainedGraphics<'_> {
        fn render(
            &mut self,
            cx: &mut uqm_engine::battle::Cx<'_>,
            _: &RenderSnapshot,
        ) -> Result<(), AdapterError> {
            let game = cx;
            assert_eq!(game.world.data.game.glob_flags, 0);
            self.events.borrow_mut().push("graphics");
            Ok(())
        }
    }
    struct RetainedAudio<'a> {
        world: usize,
        events: &'a std::cell::RefCell<Vec<&'static str>>,
    }
    impl PlanetSideAudio for RetainedAudio<'_> {
        fn play(&mut self, world: &uqm_engine::World, cue: SoundCue) -> Result<(), AdapterError> {
            assert_eq!(std::ptr::from_ref(world) as usize, self.world);
            assert_eq!(cue, SoundCue::Departs);
            self.events.borrow_mut().push("audio");
            Ok(())
        }
    }
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let mut game = Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );
    let events = std::cell::RefCell::new(Vec::new());
    let mut session = session();
    session.phase = SessionPhase::Warmup;
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(Vec::new()),
        graphics: RetainedGraphics { events: &events },
        audio: RetainedAudio {
            world: std::ptr::from_ref(&*game.world) as usize,
            events: &events,
        },
        clock: Clock::default(),
        ship: Ship::default(),
    };
    assert_eq!(
        run_frame(&mut game, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(*events.borrow(), ["audio", "graphics"]);
    assert_eq!(session.phase, SessionPhase::Launch);
    assert_eq!(adapters.clock.slept, [Tick(1)]);
}

#[test]
#[serial_test::serial]
fn warmup_transitions_to_launch_and_plays_departs_sound() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = PlanetSideSession::new(
        LanderState::new(
            SurfacePoint { x: 40, y: 20 },
            0,
            CrewCount::new(12),
            LanderUpgrades::default(),
        ),
        MineralCargo::new(100, 0, false),
    );
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput {
            thrust: true,
            ..FrameInput::default()
        }),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.phase, SessionPhase::Launch);
    assert_eq!(session.lander.position, SurfacePoint { x: 40, y: 20 });
    assert_eq!(adapters.graphics.0.len(), 1);
    assert_eq!(adapters.graphics.0[0].phase, SessionPhase::Launch);
    assert_eq!(adapters.audio.0, [SoundCue::Departs]);
    assert_eq!(adapters.clock.slept, [Tick(1)]);
}

#[test]
#[serial_test::serial]
fn frame_routes_dangerous_collision_damage_and_sounds_before_render() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(vec![(
            LanderCollision::LiveCreature {
                danger: CreatureDanger::Monstrous,
            },
            CollisionRolls {
                biological_attack: 0,
                shield: 99,
                ..CollisionRolls::default()
            },
        )]),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.lander.crew, CrewCount::new(11));
    assert_eq!(
        adapters.audio.0,
        [SoundCue::BiologicalDisaster, SoundCue::LanderInjured]
    );
    assert_eq!(adapters.graphics.0[0].lander.crew, CrewCount::new(11));
    assert_eq!(adapters.clock.slept, [Tick(1)]);
}

#[test]
#[serial_test::serial]
fn takeoff_enters_takingoff_phase_before_return_sound() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    session.minerals.collect(2, 4);
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput {
            takeoff: true,
            ..FrameInput::default()
        }),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    // First frame: takeoff is requested; session enters TakingOff phase
    // but does NOT settle immediately.
    let result = run_frame(cx, io, &mut session, &mut adapters, 1);
    assert_eq!(result, Ok(RuntimeStep::Continue));
    assert_eq!(session.phase, SessionPhase::TakingOff);
    assert!(adapters.audio.0.is_empty());
    assert!(session.lander.in_transit);
    // No ship delta applied yet — settlement happens after Return anim.
    assert!(adapters.ship.0.is_empty());
    // Lifecycle frame is rendered.
    assert_eq!(adapters.graphics.0.len(), 1);
    assert_eq!(adapters.graphics.0[0].phase, SessionPhase::TakingOff);
}

#[test]
#[serial_test::serial]
fn abort_never_applies_ship_writeback() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput {
            abort: true,
            ..FrameInput::default()
        }),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Complete(SessionOutcome::Aborted))
    );
    assert!(adapters.ship.0.is_empty());
}

#[test]
#[serial_test::serial]
fn fatal_collision_enters_explosion_phase_and_delays_settlement() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    session.lander.crew = CrewCount::new(1);
    session.minerals.collect(2, 9);
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(vec![(
            LanderCollision::LiveCreature {
                danger: CreatureDanger::Monstrous,
            },
            CollisionRolls {
                biological_attack: 0,
                shield: 99,
                ..CollisionRolls::default()
            },
        )]),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    // First frame: fatal collision enters Explosion phase. The session
    // does NOT settle immediately — it animates the explosion first.
    let result = run_frame(cx, io, &mut session, &mut adapters, 1);
    assert_eq!(result, Ok(RuntimeStep::Continue));
    assert_eq!(session.phase, SessionPhase::Explosion);
    assert_eq!(
        adapters.audio.0,
        [
            SoundCue::BiologicalDisaster,
            SoundCue::LanderInjured,
            SoundCue::Destroyed
        ]
    );
    assert!(adapters.ship.0.is_empty());
    assert_eq!(adapters.graphics.0.len(), 1);
    assert_eq!(adapters.graphics.0[0].phase, SessionPhase::Explosion);
    assert_eq!(adapters.clock.slept.len(), 1);

    // Run enough frames to complete the explosion animation.
    for _ in 0..super::super::lifecycle::EXPLOSION_TOTAL_FRAMES {
        let step = run_frame(cx, io, &mut session, &mut adapters, 1);
        if let Ok(RuntimeStep::Complete(SessionOutcome::LanderDestroyed(delta))) = step {
            assert_eq!(delta.landers, -1);
            assert_eq!(delta.element_mass, 0);
            assert_eq!(adapters.ship.0.len(), 1);
            assert_eq!(adapters.ship.0[0].landers, -1);
            return;
        }
    }
    panic!("explosion should settle as destroyed after animation");
}

#[test]
#[serial_test::serial]
fn special_pickup_effects_update_crew_and_request_takeoff() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: EffectCollision(SpecialPickupEffects {
            crew_killed: 3,
            takeoff_requested: true,
        }),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.lander.crew, CrewCount::new(9));
    assert_eq!(session.phase, SessionPhase::TakingOff);
    assert!(session.lander.in_transit);
    // Returns sound is played when entering TakingOff via special effects.
    assert!(adapters.audio.0.is_empty());
}

#[test]
#[serial_test::serial]
fn fatal_pickup_effects_keep_takeoff_before_explosion_order() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );
    for takeoff_requested in [false, true] {
        let mut session = session();
        let mut adapters = RuntimeAdapters {
            input: Input(FrameInput::default()),
            collision: EffectCollision(SpecialPickupEffects {
                crew_killed: 12,
                takeoff_requested,
            }),
            graphics: Graphics::default(),
            audio: Audio::default(),
            clock: Clock::default(),
            ship: Ship::default(),
        };
        assert_eq!(
            run_frame(cx, io, &mut session, &mut adapters, 1),
            Ok(RuntimeStep::Continue)
        );
        assert_eq!(session.lander.crew.get(), 0);
        assert_eq!(
            session.phase,
            if takeoff_requested {
                SessionPhase::Active
            } else {
                SessionPhase::Explosion
            }
        );
        assert_eq!(
            adapters.audio.0,
            if takeoff_requested {
                vec![]
            } else {
                vec![SoundCue::Destroyed]
            }
        );
    }
}

#[test]
#[serial_test::serial]
fn special_pickup_auto_takeoff_completes_without_input() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: EffectCollision(SpecialPickupEffects {
            crew_killed: 0,
            takeoff_requested: true,
        }),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.phase, SessionPhase::TakingOff);
    adapters.collision.0 = SpecialPickupEffects::default();

    let frame_limit = super::super::lifecycle::LifecycleAnimation::takeoff_total()
        + session.return_frame_count.max(1)
        + 2;
    let mut completed = None;
    for _ in 0..frame_limit {
        match run_frame(cx, io, &mut session, &mut adapters, 1).expect("special takeoff frame") {
            RuntimeStep::Continue => {}
            RuntimeStep::Complete(outcome) => {
                completed = Some(outcome);
                break;
            }
        }
    }

    assert!(matches!(completed, Some(SessionOutcome::Returned(_))));
    assert_eq!(adapters.audio.0, [SoundCue::Returns]);
    assert_eq!(session.phase, SessionPhase::Complete);
}

#[test]
#[serial_test::serial]
fn full_phase_progression_warmup_to_complete_via_takeoff() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = PlanetSideSession::new(
        LanderState::new(
            SurfacePoint::default(),
            0,
            CrewCount::new(5),
            LanderUpgrades::default(),
        ),
        MineralCargo::new(100, 0, false),
    );
    session.set_lifecycle_frame_counts(2, 2);

    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    // Warmup → Launch
    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.phase, SessionPhase::Launch);

    // Launch (2 frames)
    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.phase, SessionPhase::Landing);

    // Landing (48 frames)
    let landing_total = super::super::lifecycle::LifecycleAnimation::landing_total();
    for _ in 0..landing_total {
        assert_eq!(
            run_frame(cx, io, &mut session, &mut adapters, 1),
            Ok(RuntimeStep::Continue)
        );
    }
    assert_eq!(session.phase, SessionPhase::Active);

    // Collect minerals so we can verify the delta at settlement.
    session.minerals.collect(1, 5);

    // Active: one idle frame
    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.phase, SessionPhase::Active);

    // Request takeoff via simulation input
    let mut takeoff_input = RuntimeAdapters {
        input: Input(FrameInput {
            takeoff: true,
            ..FrameInput::default()
        }),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };
    assert_eq!(
        run_frame(cx, io, &mut session, &mut takeoff_input, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(session.phase, SessionPhase::TakingOff);

    // Takeoff (31 frames)
    let takeoff_total = super::super::lifecycle::LifecycleAnimation::takeoff_total();
    for _ in 0..takeoff_total {
        assert_eq!(
            run_frame(cx, io, &mut session, &mut takeoff_input, 1),
            Ok(RuntimeStep::Continue)
        );
    }
    assert_eq!(session.phase, SessionPhase::Return);
    assert_eq!(takeoff_input.audio.0, [SoundCue::Returns]);

    // Return (2 frames)
    assert_eq!(
        run_frame(cx, io, &mut session, &mut takeoff_input, 1),
        Ok(RuntimeStep::Continue)
    );
    let final_result = run_frame(cx, io, &mut session, &mut takeoff_input, 1);
    let Ok(RuntimeStep::Complete(SessionOutcome::Returned(delta))) = final_result else {
        panic!("expected returned outcome, got {:?}", final_result);
    };
    assert_eq!(delta.crew, 5);
    assert_eq!(delta.element_mass, 5);
    assert_eq!(delta.element_amounts[1], 5);
    assert_eq!(takeoff_input.ship.0.len(), 1);
    assert_eq!(takeoff_input.ship.0[0].element_mass, 5);
    assert_eq!(session.phase, SessionPhase::Complete);
}

#[test]
#[serial_test::serial]
fn cargo_meters_update_every_active_frame() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    session.minerals.collect(0, 3);
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    run_frame(cx, io, &mut session, &mut adapters, 1).unwrap();
    assert_eq!(adapters.graphics.0.last().unwrap().mineral_level, 3);
    assert_eq!(adapters.graphics.0.last().unwrap().biological_level, 0);

    // Simulate a bio pickup mid-session.
    session.biological.collect(2);
    run_frame(cx, io, &mut session, &mut adapters, 1).unwrap();
    assert_eq!(adapters.graphics.0.last().unwrap().biological_level, 2);
}

#[test]
#[serial_test::serial]
fn lifecycle_phases_render_with_animation_frame_and_offset() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = PlanetSideSession::new(
        LanderState::new(
            SurfacePoint::default(),
            0,
            CrewCount::new(5),
            LanderUpgrades::default(),
        ),
        MineralCargo::new(100, 0, false),
    );
    session.set_lifecycle_frame_counts(5, 3);
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    // Warmup → Launch, first launch frame
    run_frame(cx, io, &mut session, &mut adapters, 1).unwrap();
    assert_eq!(session.phase, SessionPhase::Launch);
    let snap = &adapters.graphics.0[0];
    assert_eq!(snap.phase, SessionPhase::Launch);
    assert_eq!(snap.animation_frame, 0);

    // Advance one launch frame
    run_frame(cx, io, &mut session, &mut adapters, 1).unwrap();
    let snap = adapters.graphics.0.last().unwrap();
    assert_eq!(snap.phase, SessionPhase::Launch);
    assert_eq!(snap.animation_frame, 1);

    // Skip to Landing
    for _ in 0..5 {
        run_frame(cx, io, &mut session, &mut adapters, 1).unwrap();
    }
    assert_eq!(session.phase, SessionPhase::Landing);
    let snap = adapters.graphics.0.last().unwrap();
    assert_eq!(snap.phase, SessionPhase::Landing);
    // During idle portion, offset is -DISTANCE_COVERED.
    assert_eq!(
        snap.lifecycle_offset,
        -super::super::lifecycle::DISTANCE_COVERED
    );
}

#[test]
#[serial_test::serial]
fn adapter_failure_stops_the_frame_as_a_typed_error() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    struct FailingInput;
    impl PlanetSideInput for FailingInput {
        fn poll(&mut self) -> Result<FrameInput, AdapterError> {
            Err(AdapterError::new("poll_input"))
        }
    }

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: FailingInput,
        collision: Collisions(Vec::new()),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };
    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Err(RuntimeError::Adapter(AdapterError::new("poll_input")))
    );
}

/// Collision adapter that tracks registered shots and world steps for
/// integration testing of the frame loop.
#[derive(Default)]
struct WorldTrackingCollision {
    registered_shots: Vec<super::super::simulation::Shot>,
    world_steps: usize,
}

impl PlanetSideCollision for WorldTrackingCollision {
    fn contacts(&mut self, _lander: &LanderState) -> Result<Vec<CollisionContact>, AdapterError> {
        Ok(Vec::new())
    }

    fn register_shot(&mut self, shot: super::super::simulation::Shot) -> Result<(), AdapterError> {
        self.registered_shots.push(shot);
        Ok(())
    }

    fn step_world(
        &mut self,
        _lander: &LanderState,
        _chances: super::super::world::HazardChances,
    ) -> Result<WorldStepResult, AdapterError> {
        self.world_steps += 1;
        Ok(WorldStepResult::default())
    }
}

#[test]
#[serial_test::serial]
fn spawn_shot_effect_registers_shot_in_collision_adapter() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput {
            fire: true,
            ..FrameInput::default()
        }),
        collision: WorldTrackingCollision::default(),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    assert_eq!(
        run_frame(cx, io, &mut session, &mut adapters, 1),
        Ok(RuntimeStep::Continue)
    );
    assert_eq!(
        adapters.collision.registered_shots.len(),
        1,
        "SpawnShot effect must reach the collision adapter"
    );
    assert_eq!(
        adapters.collision.registered_shots[0].life, 12,
        "shot must have 12-tick lifetime"
    );
}

#[test]
#[serial_test::serial]
fn world_step_advances_each_active_frame() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: WorldTrackingCollision::default(),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    for _ in 0..3 {
        assert_eq!(
            run_frame(cx, io, &mut session, &mut adapters, 1),
            Ok(RuntimeStep::Continue)
        );
    }
    assert_eq!(
        adapters.collision.world_steps, 3,
        "world must advance once per active frame"
    );
}

// --- Focused tests for the units extracted from run_frame ---

#[test]
#[serial_test::serial]
fn begin_explosion_sets_the_phase_resets_the_animation_and_sounds_once() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    session.animation.advance(99);
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(vec![]),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    begin_explosion(cx, io, &mut session, &mut adapters).expect("explosion starts");

    assert_eq!(session.phase, SessionPhase::Explosion);
    assert_eq!(session.animation.frame(), 0, "animation restarts from zero");
    assert_eq!(adapters.audio.0, [SoundCue::Destroyed]);
}

#[test]
#[serial_test::serial]
fn continue_after_lifecycle_renders_before_sleeping() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );
    let mut session = session();
    session.phase = SessionPhase::Return;
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(vec![]),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    let step = continue_after_lifecycle(cx, io, &session, &mut adapters, Tick(7));

    assert_eq!(step, Ok(RuntimeStep::Continue));
    assert_eq!(adapters.graphics.0.len(), 1, "the frame is presented");
    assert_eq!(
        adapters.clock.slept,
        [Tick(7)],
        "the frame waits out its deadline after presenting"
    );
}

#[test]
#[serial_test::serial]
fn step_surface_world_reports_no_early_exit_while_crew_survive() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput::default()),
        collision: Collisions(vec![]),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    let early =
        step_surface_world(cx, io, &mut session, &mut adapters, Tick(1)).expect("world steps");

    assert_eq!(early, None, "a survivable frame continues to contacts");
    assert_ne!(session.phase, SessionPhase::Explosion);
}

#[test]
#[serial_test::serial]
fn run_lander_simulation_reports_an_abort_without_presenting_a_frame() {
    let mut observer = uqm_engine::observe::Unobserved;
    let io = &mut uqm_engine::observe::Io {
        observer: &mut observer,
    };
    let mut owner = uqm_engine::Game::new();
    let mut battle = uqm_engine::battle::Battle::new();
    let cx = &mut uqm_engine::battle::Cx::new(
        &mut battle,
        &mut owner.world,
        &mut owner.kernel,
        uqm_engine::math::random,
    );

    let mut session = session();
    let mut adapters = RuntimeAdapters {
        input: Input(FrameInput {
            abort: true,
            ..FrameInput::default()
        }),
        collision: Collisions(vec![]),
        graphics: Graphics::default(),
        audio: Audio::default(),
        clock: Clock::default(),
        ship: Ship::default(),
    };

    let early = run_lander_simulation(cx, io, &mut session, &mut adapters, Tick(3))
        .expect("simulation ticks");

    assert_eq!(
        early,
        Some(RuntimeStep::Complete(SessionOutcome::Aborted)),
        "aborting ends the trip immediately"
    );
    assert!(
        adapters.graphics.0.is_empty(),
        "an aborted frame presents nothing"
    );
}
