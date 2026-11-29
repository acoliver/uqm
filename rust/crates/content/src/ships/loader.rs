//! Load a species descriptor from its definition and admit its assets.
use uqm_engine::species::Species;

/// Build `species`' descriptor and load its catalog assets, plus its combat
/// assets for `battle`. A descriptor whose required assets fail is released
/// through its owner before this returns `None`.
pub fn load_descriptor(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    content: &uqm_engine::resource::Content,
    trace: &uqm_engine::collections::observation::Sink,
    world: &mut uqm_engine::World,
    species: Species,
    battle: bool,
) -> Option<uqm_engine::battle::RaceDesc> {
    let mut descriptor = crate::ships::races::descriptor(world, species);
    let admitted = match descriptor.initialize_assets(renderer, content, trace, battle) {
        Ok(admitted) => admitted,
        Err(error) => {
            uqm_engine::log_abi::log_message(
                uqm_engine::logging::LogLevel::Warning,
                &format!("ship {} assets unavailable: {error}", species.id()),
            );
            false
        }
    };
    if !admitted {
        descriptor.unload(world, trace, true);
        return None;
    }
    Some(descriptor)
}
