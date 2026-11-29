//! Synchronous PlanetSide orchestration over typed runtime adapters.

use super::collision::{
    resolve_lander_collision, CollisionOutcome, CollisionRolls, CollisionState, LanderCollision,
};
use super::entities::SurfaceEntityId;
use super::hazards::SoundCue;
use super::session::{PlanetSideSession, SessionOutcome, SessionPhase, ShipDelta};
use super::simulation::{self, FrameInput, LanderState, Shot, SimulationEffect, TickResult};
use super::special_effects::SpecialPickupEffects;
use super::world::{HazardChances, HazardSpawn, WorldStepEffects};
use uqm_engine::{battle::Cx, observe::Io};

/// Canonical planet-side simulation cadence.
pub const PLANET_SIDE_HZ: u32 = 35;

/// Monotonic runtime deadline in engine clock units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tick(pub u32);

/// Rendering snapshot. It contains no resource handle or C pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderSnapshot {
    pub phase: SessionPhase,
    pub lander: LanderState,
    pub mineral_level: u16,
    pub biological_level: u16,
    /// Lifecycle animation state (current frame counter).
    pub animation_frame: u16,
    /// Vertical offset for landing/takeoff transitions (≤ 0).
    pub lifecycle_offset: i32,
}

impl RenderSnapshot {
    /// Current animation frame within the lifecycle phase.
    #[must_use]
    pub const fn animation_frame(&self) -> u16 {
        self.animation_frame
    }

    /// Vertical pixel offset for the landing/takeoff transition (≤ 0).
    #[must_use]
    pub const fn lifecycle_offset(&self) -> i32 {
        self.lifecycle_offset
    }
}

/// Error returned by a concrete runtime adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterError {
    pub operation: &'static str,
    pub batch_depth_corrections: i32,
}

impl AdapterError {
    #[must_use]
    pub const fn new(operation: &'static str) -> Self {
        Self {
            operation,
            batch_depth_corrections: 0,
        }
    }
}

/// Gameplay input adapter.
pub trait PlanetSideInput {
    fn poll(&mut self) -> Result<FrameInput, AdapterError>;
}

/// One geometry contact with its Rust entity identity preserved for commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollisionContact {
    pub entity: Option<SurfaceEntityId>,
    pub collision: LanderCollision,
    pub rolls: CollisionRolls,
}

/// Result of stepping the surface world for one frame.
///
/// The collision adapter returns this so the runtime can play hazard sounds,
/// apply lightning crew kills, and request takeoff when the lander is destroyed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldStepResult {
    /// World simulation effects (canned creatures, spawns, sounds).
    pub effects: WorldStepEffects,
    /// Hazard spawns produced this frame, ready for entity insertion.
    pub hazard_spawns: Vec<HazardSpawn>,
    /// Crew killed by lightning strikes this frame.
    pub lightning_kills: u8,
}

/// Collision geometry and interaction adapter. Gameplay resolution stays in
/// Rust; `commit` applies accepted pickup outcomes to world persistence.
///
/// The adapter also owns the synchronized surface world (entities, frames,
/// masks), so it is responsible for registering shots spawned by the lander
/// reducer and stepping the deterministic world simulation each frame.
pub trait PlanetSideCollision {
    /// Collision rolls draw from the game's `random` stream.
    fn contacts(
        &mut self,
        lander: &LanderState,
        random: &mut uqm_engine::math::RandomContext,
    ) -> Result<Vec<CollisionContact>, AdapterError>;

    fn commit(
        &mut self,
        _cx: &mut Cx<'_>,
        _io: &mut Io<'_>,
        _contact: CollisionContact,
        _outcome: &CollisionOutcome,
        _crew: u8,
    ) -> Result<SpecialPickupEffects, AdapterError> {
        Ok(SpecialPickupEffects::default())
    }

    /// Register a shot spawned by the lander reducer into the shared world,
    /// frames, and masks.
    fn register_shot(&mut self, _shot: Shot) -> Result<(), AdapterError> {
        Ok(())
    }

    /// Step the surface world for one frame: creature AI, shot movement/lifetime,
    /// shot-creature collisions, and hazard spawning.
    fn step_world(
        &mut self,
        _lander: &LanderState,
        _chances: HazardChances,
        _random: &mut uqm_engine::math::RandomContext,
    ) -> Result<WorldStepResult, AdapterError> {
        Ok(WorldStepResult::default())
    }

    /// Apply the results of a world step: insert hazard spawns, transform canned
    /// creatures, and play hazard sounds.
    fn apply_world_step(
        &mut self,
        _cx: &mut Cx<'_>,
        _io: &mut Io<'_>,
        _result: &WorldStepResult,
        _audio: &mut impl PlanetSideAudio,
    ) -> Result<(), AdapterError> {
        Ok(())
    }
}

/// Graphics adapter for a complete deterministic frame snapshot.
pub trait PlanetSideGraphics {
    fn render(&mut self, cx: &mut Cx<'_>, snapshot: &RenderSnapshot) -> Result<(), AdapterError>;
}

/// Audio adapter consuming typed gameplay cues.
pub trait PlanetSideAudio {
    fn play(&mut self, _world: &uqm_engine::World, cue: SoundCue) -> Result<(), AdapterError>;
}

/// Monotonic clock adapter. The core never sleeps directly.
pub trait PlanetSideClock {
    fn now(&self) -> Tick;
    fn sleep_until(&mut self, io: &mut Io<'_>, deadline: Tick) -> Result<(), AdapterError>;
}

/// Orbit ship-state adapter. A trip is committed with one typed delta.
pub trait ShipStatusPort {
    fn apply(&mut self, cx: &mut Cx<'_>, delta: &ShipDelta) -> Result<(), AdapterError>;

    fn abort(&mut self) {}
}

/// Failure from one synchronous runtime frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    Adapter(AdapterError),
}

impl From<AdapterError> for RuntimeError {
    fn from(value: AdapterError) -> Self {
        Self::Adapter(value)
    }
}

/// Result of one runtime frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeStep {
    Continue,
    Complete(SessionOutcome),
}

/// Concrete adapter bundle used by the synchronous runtime.
pub struct RuntimeAdapters<I, C, G, A, K, S> {
    pub input: I,
    pub collision: C,
    pub graphics: G,
    pub audio: A,
    pub clock: K,
    pub ship: S,
}

/// Drive one canonical frame and execute its typed effects in source order.
pub fn run_frame<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    tick_period: u32,
) -> Result<RuntimeStep, RuntimeError>
where
    I: PlanetSideInput,
    C: PlanetSideCollision,
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
    S: ShipStatusPort,
{
    let deadline = Tick(adapters.clock.now().0.wrapping_add(tick_period));
    let input = if session.phase == SessionPhase::Active {
        Some(adapters.input.poll()?)
    } else {
        None
    };
    run_frame_at(cx, io, session, adapters, deadline, input)
}

pub(crate) fn run_frame_at<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
    input: Option<FrameInput>,
) -> Result<RuntimeStep, RuntimeError>
where
    I: PlanetSideInput,
    C: PlanetSideCollision,
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
    S: ShipStatusPort,
{
    if matches!(
        session.phase,
        SessionPhase::Warmup
            | SessionPhase::Launch
            | SessionPhase::Landing
            | SessionPhase::TakingOff
    ) {
        run_transition_frame(cx, io, session, adapters, deadline)?;
        return Ok(RuntimeStep::Continue);
    }

    match session.phase {
        SessionPhase::Return => return run_return_frame(cx, io, session, adapters, deadline),
        SessionPhase::Explosion => return run_explosion_frame(cx, io, session, adapters, deadline),
        SessionPhase::Active | SessionPhase::Complete | SessionPhase::Aborted => {}
        SessionPhase::Warmup
        | SessionPhase::Launch
        | SessionPhase::Landing
        | SessionPhase::TakingOff => unreachable!("transition phases return before gameplay"),
    }

    debug_assert!(
        session.phase == SessionPhase::Active,
        "run_frame gameplay body reached in non-Active phase: {:?}",
        session.phase
    );

    if let Some(step) = apply_lander_input(
        cx,
        io,
        session,
        adapters,
        deadline,
        input.unwrap_or_else(|| panic!("active PlanetSide frame requires input")),
    )? {
        return Ok(step);
    }

    if let Some(step) = step_surface_world(cx, io, session, adapters, deadline)? {
        return Ok(step);
    }

    if let Some(step) = resolve_lander_contacts(cx, io, session, adapters, deadline)? {
        return Ok(step);
    }

    render_active_frame(cx, io, session, adapters, deadline)
}

/// Present the lifecycle graphic and wait out the frame.
///
/// Every path that keeps the session alive without settling ends this way, so
/// the ordering of render before sleep lives in one place.
fn continue_after_lifecycle<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<RuntimeStep, RuntimeError>
where
    G: PlanetSideGraphics,
    K: PlanetSideClock,
{
    render_lifecycle(cx, io, session, adapters)?;
    adapters.clock.sleep_until(io, deadline)?;
    Ok(RuntimeStep::Continue)
}

/// Begin the destruction sequence once the last crew member dies.
fn begin_explosion<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    _io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
) -> Result<(), RuntimeError>
where
    A: PlanetSideAudio,
{
    session.phase = SessionPhase::Explosion;
    session.animation.reset();
    adapters.audio.play(cx.world, SoundCue::Destroyed)?;
    Ok(())
}

/// Advance the return ascent, settling the trip once the animation completes.
fn run_return_frame<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<RuntimeStep, RuntimeError>
where
    G: PlanetSideGraphics,
    K: PlanetSideClock,
    S: ShipStatusPort,
{
    if !session.advance_return() {
        return continue_after_lifecycle(cx, io, session, adapters, deadline);
    }

    let outcome = session.settle();
    if let SessionOutcome::Returned(delta) | SessionOutcome::LanderDestroyed(delta) = &outcome {
        adapters.ship.apply(cx, delta)?;
    }
    adapters.clock.sleep_until(io, deadline)?;
    Ok(RuntimeStep::Complete(outcome))
}

/// Advance the destruction animation, settling once it completes.
fn run_explosion_frame<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<RuntimeStep, RuntimeError>
where
    G: PlanetSideGraphics,
    K: PlanetSideClock,
    S: ShipStatusPort,
{
    if !session.advance_explosion() {
        return continue_after_lifecycle(cx, io, session, adapters, deadline);
    }

    let outcome = session.settle();
    if let SessionOutcome::LanderDestroyed(delta) = &outcome {
        adapters.ship.apply(cx, delta)?;
    }
    render_lifecycle(cx, io, session, adapters)?;
    adapters.clock.sleep_until(io, deadline)?;
    Ok(RuntimeStep::Complete(outcome))
}

/// Poll the player and advance the lander for one gameplay tick.
///
/// Returns `Some` when the tick ends the frame, either by aborting the trip or
/// by entering the takeoff animation.
#[cfg(test)]
fn run_lander_simulation<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<Option<RuntimeStep>, RuntimeError>
where
    I: PlanetSideInput,
    C: PlanetSideCollision,
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
    S: ShipStatusPort,
{
    let input = adapters.input.poll()?;
    apply_lander_input(cx, io, session, adapters, deadline, input)
}

fn apply_lander_input<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
    input: FrameInput,
) -> Result<Option<RuntimeStep>, RuntimeError>
where
    C: PlanetSideCollision,
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
    S: ShipStatusPort,
{
    match simulation::tick(&mut session.lander, input) {
        TickResult::Aborted => {
            session.abort();
            adapters.ship.abort();
            Ok(Some(RuntimeStep::Complete(SessionOutcome::Aborted)))
        }
        TickResult::Takeoff => {
            // Enter the takeoff animation without settling. Settlement happens
            // only after the TakingOff → Return sequence completes.
            session.request_takeoff();
            continue_after_lifecycle(cx, io, session, adapters, deadline).map(Some)
        }
        TickResult::Continue(effects) => {
            execute_simulation_effects(
                cx,
                io,
                &mut adapters.collision,
                &mut adapters.audio,
                effects,
            )?;
            Ok(None)
        }
    }
}

/// Step creature AI, shots and hazards, applying any lightning casualties.
///
/// Returns `Some` when the casualties destroy the lander and end the frame.
fn step_surface_world<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<Option<RuntimeStep>, RuntimeError>
where
    C: PlanetSideCollision,
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
{
    let world_result = adapters.collision.step_world(
        &session.lander,
        session.hazard_chances,
        &mut cx.world.random,
    )?;
    adapters
        .collision
        .apply_world_step(cx, io, &world_result, &mut adapters.audio)?;

    if world_result.lightning_kills == 0 {
        return Ok(None);
    }

    session.lander.crew.lose(world_result.lightning_kills);
    if session.lander.crew.get() > 0 {
        return Ok(None);
    }

    begin_explosion(cx, io, session, adapters)?;
    continue_after_lifecycle(cx, io, session, adapters, deadline).map(Some)
}

/// Resolve every contact the lander made this frame.
///
/// Returns `Some` when a contact ends the frame, either by requesting takeoff
/// (a special pickup) or by destroying the lander.
fn resolve_lander_contacts<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<Option<RuntimeStep>, RuntimeError>
where
    C: PlanetSideCollision,
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
{
    for contact in adapters
        .collision
        .contacts(&session.lander, &mut cx.world.random)?
    {
        let outcome = resolve_lander_collision(
            &mut CollisionState {
                crew: &mut session.lander.crew,
                shields: session.lander.upgrades.shields,
                minerals: &mut session.minerals,
                biological: &mut session.biological,
            },
            contact.collision,
            contact.rolls,
        );
        execute_collision_effects(cx, io, &mut adapters.audio, &outcome)?;
        let effects =
            adapters
                .collision
                .commit(cx, io, contact, &outcome, session.lander.crew.get())?;
        session.lander.crew.lose(effects.crew_killed);

        if effects.takeoff_requested {
            session.request_takeoff();
            return continue_after_lifecycle(cx, io, session, adapters, deadline).map(Some);
        }
        if session.lander.crew.get() == 0 {
            begin_explosion(cx, io, session, adapters)?;
            return continue_after_lifecycle(cx, io, session, adapters, deadline).map(Some);
        }
    }
    Ok(None)
}

/// Present an ordinary gameplay frame.
///
/// The cargo meters are rendered from current levels so the life meter visibly
/// fills on every pickup.
fn render_active_frame<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<RuntimeStep, RuntimeError>
where
    G: PlanetSideGraphics,
    K: PlanetSideClock,
{
    adapters.graphics.render(
        cx,
        &RenderSnapshot {
            phase: session.phase,
            lander: session.lander.clone(),
            mineral_level: session.minerals.level(),
            biological_level: session.biological.level(),
            animation_frame: 0,
            lifecycle_offset: 0,
        },
    )?;
    adapters.clock.sleep_until(io, deadline)?;
    Ok(RuntimeStep::Continue)
}

fn run_transition_frame<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    session: &mut PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
    deadline: Tick,
) -> Result<(), RuntimeError>
where
    G: PlanetSideGraphics,
    A: PlanetSideAudio,
    K: PlanetSideClock,
{
    match session.phase {
        SessionPhase::Warmup => {
            session.phase = SessionPhase::Launch;
            session.animation.reset();
            adapters.audio.play(cx.world, SoundCue::Departs)?;
        }
        SessionPhase::Launch => {
            if session.advance_launch() {
                session.phase = SessionPhase::Landing;
                session.animation.reset();
            }
        }
        SessionPhase::Landing => {
            if session.advance_landing() {
                session.phase = SessionPhase::Active;
                session.lander.in_transit = false;
                session.animation.reset();
            }
        }
        SessionPhase::TakingOff => {
            if session.advance_takeoff() {
                session.phase = SessionPhase::Return;
                session.animation.reset();
                adapters.audio.play(cx.world, SoundCue::Returns)?;
            }
        }
        _ => unreachable!("run_transition_frame requires a transition phase"),
    }
    render_lifecycle(cx, io, session, adapters)?;
    adapters.clock.sleep_until(io, deadline)?;
    Ok(())
}

/// Render one lifecycle animation frame (Launch, Landing, TakingOff, Return,
/// Explosion).
fn render_lifecycle<I, C, G, A, K, S>(
    cx: &mut Cx<'_>,
    _io: &mut Io<'_>,
    session: &PlanetSideSession,
    adapters: &mut RuntimeAdapters<I, C, G, A, K, S>,
) -> Result<(), RuntimeError>
where
    G: PlanetSideGraphics,
{
    let offset = match session.phase {
        SessionPhase::Landing => session.animation.landing_offset(),
        SessionPhase::TakingOff => session.animation.takeoff_offset(),
        _ => 0,
    };
    adapters.graphics.render(
        cx,
        &RenderSnapshot {
            phase: session.phase,
            lander: session.lander.clone(),
            mineral_level: session.minerals.level(),
            biological_level: session.biological.level(),
            animation_frame: session.animation.frame(),
            lifecycle_offset: offset,
        },
    )?;
    Ok(())
}

fn execute_simulation_effects<C: PlanetSideCollision, A: PlanetSideAudio>(
    cx: &mut Cx<'_>,
    _io: &mut Io<'_>,
    collision: &mut C,
    audio: &mut A,
    effects: Vec<SimulationEffect>,
) -> Result<(), AdapterError> {
    for effect in effects {
        match effect {
            SimulationEffect::Play(cue) => audio.play(cx.world, cue)?,
            SimulationEffect::SpawnShot(shot) => collision.register_shot(shot)?,
        }
    }
    Ok(())
}

fn execute_collision_effects<A: PlanetSideAudio>(
    cx: &mut Cx<'_>,
    _io: &mut Io<'_>,
    audio: &mut A,
    outcome: &CollisionOutcome,
) -> Result<(), AdapterError> {
    if let CollisionOutcome::CrewDamage(damage) = outcome {
        for cue in &damage.sounds {
            audio.play(cx.world, *cue)?;
        }
    } else if let CollisionOutcome::Cargo { pickup, .. } = outcome {
        let cue = if matches!(pickup, super::cargo::CargoPickup::Full) {
            SoundCue::Full
        } else {
            SoundCue::Pickup
        };
        audio.play(cx.world, cue)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "runtime_settlement_tests.rs"]
mod settlement_tests;
