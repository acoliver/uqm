//! Publication requests made by the single synchronous frame driver.

use uqm_engine::graphics::renderer::Renderer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationBoundary {
    LoopEntry,
    CallbackComplete,
}

/// U03 chooses when to publish. The renderer owns the publication itself.
pub fn notify_present(renderer: &Renderer, _boundary: PresentationBoundary) {
    renderer.commit();
}
