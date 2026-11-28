//! Publication requests made by the single synchronous frame driver.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationBoundary {
    LoopEntry,
    CallbackComplete,
}

/// Execute committed draws without publishing a frame.
pub fn drain_committed_draws() {
    uqm_engine::graphics::state::flush_ex(true);
}

/// U03 chooses when to publish. The renderer owns the publication itself.
pub fn notify_present(_boundary: PresentationBoundary) {
    drain_committed_draws();
    uqm_engine::graphics::present::swap_buffers(uqm_engine::graphics::present::Redraw::No);
}
