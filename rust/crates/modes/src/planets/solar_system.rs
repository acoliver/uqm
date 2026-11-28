//! The solar-system visit owned by exploration, not published through a pointer.

use uqm_engine::{
    battle::Cx,
    input::Frame,
    observe::{CheckpointView, Injected, InputView, Io},
    world::{
        generation::{Body, SolarSnapshot, SolarSys},
        StarId,
    },
    World,
};

const SOL_DEFINED: u8 = 1;
const SAMATRA_DEFINED: u8 = 29;
const PLANET_NUMBER_BASE: u16 = 375;
const STARBASE_STRING_BASE: u16 = 422;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemLocation {
    Outer,
    Inner(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyLocation {
    pub star: StarId,
    pub body: Body,
}

impl BodyLocation {
    pub fn new(star: StarId, body: Body) -> Self {
        Self { star, body }
    }

    pub fn persistence_key(self) -> (u16, u8, u8) {
        let star = u16::try_from(self.star.0)
            .unwrap_or_else(|_| panic!("star exceeds planet persistence encoding"));
        let planet = match self.body {
            Body::Planet(planet) | Body::Moon { planet, .. } => planet,
        };
        (star, planet, self.body.persistence_moon())
    }

    pub fn node_key(self, node: u8) -> (u16, u8, u8, u8) {
        let (star, planet, moon) = self.persistence_key();
        (star, planet, moon, node)
    }
}

pub struct SolarSystem {
    pub sys: SolarSys<'static>,
    star: StarId,
    location: SystemLocation,
    selected: Option<Body>,
    in_orbit: bool,
    pub in_ip_flight: bool,
    pub(super) completed_flight_frames: u32,
    pub wait_intersect: u16,
    pub draw_order: [Option<u8>; 17],
    pub turn_counter: u8,
    pub turn_wait: u8,
    pub thrust_counter: u8,
    pub max_ship_speed: u8,
    pub(super) coordinates: Option<super::solar_coords::SolarCoordinates>,
    pub(super) system_image: Option<uqm_engine::graphics::drawable::LoadedDrawable>,
    pub(super) stars: Option<uqm_engine::graphics::drawable::LoadedDrawable>,
    pub(super) scale_rect: uqm_engine::graphics::geometry::Rect,
}

impl SolarSystem {
    pub fn named_body_index(&self) -> Option<u16> {
        let body = self.selected_body()?;
        let planet = body.planet() as u16;
        match (self.sys.star_index(), body) {
            (SOL_DEFINED, Body::Planet(_)) => Some(PLANET_NUMBER_BASE + planet),
            (SOL_DEFINED, Body::Moon { moon, .. }) => match (planet, moon) {
                (2, 0) => Some(STARBASE_STRING_BASE),
                (2, 1) => Some(PLANET_NUMBER_BASE + 9),
                (4, 0..=3) => Some(PLANET_NUMBER_BASE + 10 + u16::from(moon)),
                (5, 0) => Some(PLANET_NUMBER_BASE + 14),
                (7, 0) => Some(PLANET_NUMBER_BASE + 15),
                _ => None,
            },
            (SAMATRA_DEFINED, Body::Moon { planet: 4, moon: 0 }) => Some(PLANET_NUMBER_BASE + 32),
            _ => None,
        }
    }

    pub fn new(world: &World, star: StarId) -> Self {
        let descriptor = &world.catalog()[star.0];
        Self {
            sys: SolarSys::new(
                &super::tables::PLANET_ARRAY,
                descriptor.star_type,
                descriptor.index,
                uqm_engine::math::RandomContext::with_seed(12345),
            ),
            star,
            location: SystemLocation::Outer,
            selected: None,
            in_orbit: false,
            in_ip_flight: false,
            completed_flight_frames: 0,
            wait_intersect: 0,
            draw_order: [None; 17],
            turn_counter: 0,
            turn_wait: 0,
            thrust_counter: 0,
            max_ship_speed: 0,
            coordinates: None,
            system_image: None,
            stars: None,
            scale_rect: Default::default(),
        }
    }

    pub(super) fn coordinates(&self) -> super::solar_coords::SolarCoordinates {
        self.coordinates
            .unwrap_or_else(|| panic!("solar presentation is not initialized"))
    }

    pub(super) fn clear_system_image(&mut self) {
        self.system_image = None;
    }

    pub fn star(&self) -> StarId {
        self.star
    }

    pub fn location(&self) -> SystemLocation {
        self.location
    }

    pub fn selected_body(&self) -> Option<Body> {
        self.selected
    }

    pub fn require_body(&self) -> Body {
        match self.selected {
            Some(body) => body,
            None => panic!("solar body operation requires a selection"),
        }
    }

    pub fn in_orbit(&self) -> bool {
        self.in_orbit
    }

    pub fn enter_inner(&mut self, planet: u8) {
        assert!(
            planet < self.sys.sun.num_planets,
            "inner planet is not in the system"
        );
        self.location = SystemLocation::Inner(planet);
        self.selected = Some(Body::Planet(planet));
        self.in_orbit = false;
    }

    pub fn select_body(&mut self, body: Body) {
        assert_eq!(
            self.location,
            SystemLocation::Inner(body.planet() as u8),
            "orbit body belongs to another inner system",
        );
        if let Body::Moon { planet, moon } = body {
            assert!(
                moon < self.sys.planets[usize::from(planet)].num_planets,
                "orbit moon is not in the inner system",
            );
        }
        self.selected = Some(body);
    }

    pub fn enter_orbit(&mut self, body: Body) {
        self.select_body(body);
        self.in_orbit = true;
    }

    /// Interrupted orbit input retains its selected body until visit teardown.
    pub fn finish_orbit(&mut self) {
        self.in_orbit = false;
    }

    pub fn leave_inner(&mut self) {
        self.location = SystemLocation::Outer;
        self.selected = None;
        self.in_orbit = false;
    }

    pub fn snapshot(&self, screen: (i32, i32)) -> SolarSnapshot {
        SolarSnapshot {
            star: self.star,
            generator_index: self.sys.star_index(),
            retrieval_masks: self.sys.info.planet_info.scan_retrieve_mask,
            screen,
            in_ip_flight: self.in_ip_flight,
            flight_admission: false,
            completed_flight_frames: self.completed_flight_frames,
            in_orbit: self.in_orbit,
            wait_intersect: self.wait_intersect,
            inner_planet: match self.location {
                SystemLocation::Outer => None,
                SystemLocation::Inner(planet) => Some(planet),
            },
            selected: self.selected,
            zoom_radius: self.sys.sun.radius,
            sun_location: self.sys.sun.location,
            planet_count: self.sys.sun.num_planets,
            planets: self.sys.planets.each_ref().map(Into::into),
            moons: self.sys.moons.each_ref().map(Into::into),
        }
    }

    pub fn refresh_frame(&self, cx: &mut Cx<'_>) -> SolarSnapshot {
        let snapshot = self.snapshot(cx.screen_dimensions());
        cx.solar_frame = Some(snapshot);
        snapshot
    }

    pub fn observe(&self, cx: &mut Cx<'_>, io: &mut Io<'_>) {
        let snapshot = self.refresh_frame(cx);
        io.observer
            .checkpoint(&CheckpointView::Solar(Some(&snapshot)));
    }

    pub fn run_input(
        &mut self,
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        reset: bool,
        step: impl FnMut(&mut Cx<'_>, &mut Io<'_>, &mut SolarSystem) -> bool,
    ) {
        let effects = std::cell::Cell::new(None);
        let mut input = cx.reborrow();
        input.solar_flight = Some(&effects);
        input.run_input_frame(io, reset, &mut SolarInput { solar: self, step });
        cx.solar_frame = input.solar_frame;
    }

    pub fn apply_input_effects(&mut self, cx: &Cx<'_>) {
        if let Some(flight) = cx.solar_flight.and_then(std::cell::Cell::take) {
            self.max_ship_speed = flight.max_ship_speed;
            self.turn_wait = flight.turn_wait;
        }
    }

    pub fn selected_location(&self) -> BodyLocation {
        self.body_location(self.require_body())
    }

    pub fn body_location(&self, body: Body) -> BodyLocation {
        BodyLocation::new(self.star, body)
    }
}

struct SolarInput<'a, Step> {
    solar: &'a mut SolarSystem,
    step: Step,
}

impl<Step> Frame for SolarInput<'_, Step>
where
    Step: FnMut(&mut Cx<'_>, &mut Io<'_>, &mut SolarSystem) -> bool,
{
    fn admit(&mut self, cx: &mut Cx<'_>, io: &mut Io<'_>, view: InputView) -> Injected {
        let mut snapshot = self.solar.refresh_frame(cx);
        snapshot.flight_admission =
            matches!(view, InputView::BeforeUpdate) && snapshot.in_ip_flight && !snapshot.in_orbit;
        io.observer
            .checkpoint(&CheckpointView::Solar(Some(&snapshot)));
        uqm_engine::input::admit_observer(cx, io, view)
    }

    fn frame(&mut self, cx: &mut Cx<'_>, io: &mut Io<'_>) -> bool {
        self.solar.apply_input_effects(cx);
        let running = (self.step)(cx, io, self.solar);
        self.solar.apply_input_effects(cx);
        running
    }
}

#[cfg(test)]
mod tests;
