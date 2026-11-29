//! Called only from planets_parity's existing serialized global-state owner.
use uqm_engine::graphics::{geometry::Color, geometry::Point};
use uqm_engine::math::RandomContext;
use uqm_modes::planets::render::sphere_geometry as geometry;
#[path = "sphere_cases.rs"]
mod cases;

/// Sphere geometry takes no game, so it cannot reach the gameplay stream; the
/// supplied per-system stream must also stay where it was.
struct SavedState<'a> {
    rng: &'a RandomContext,
    system_seed: u32,
}
impl<'a> SavedState<'a> {
    fn snapshot(rng: &'a RandomContext) -> Self {
        Self {
            rng,
            system_seed: rng.seed(),
        }
    }
    fn check(&self) {
        assert_eq!(self.rng.seed(), self.system_seed);
    }
}

pub fn rust_matches_fixture_without_rng_effects(rng: &RandomContext) {
    let saved = SavedState::snapshot(rng);
    assert_eq!(super::ScreenWidth, 320, "native runtime logical width");
    saved.check();
    cases::check_fixture(&cases::rust_output());
    saved.check();
    cases::report_coverage();
}
