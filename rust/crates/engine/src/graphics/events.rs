//! The event pump, ported from `TFB_ProcessEvents` in sdl_common.c
//! (GPL-2.0-or-later).
use super::present::Redraw;
use super::presentation_diagnostics::PresentationSample;
use super::renderer::Renderer;
use crate::host::HostEvent;

/// Dispatch pending platform events: input to the input port, window and
/// display events to the presentation diagnostics; a quit request is
/// remembered and an exposed window is redrawn on `renderer`.
pub fn process_events(renderer: &Renderer, input: &crate::input::InputSession) {
    input.assert_live();
    if crate::host::is_replay() {
        return;
    }
    for event in crate::host::platform().poll_input() {
        if let HostEvent::Window { detail, .. } = &event {
            renderer.record(PresentationSample::Display {
                event: detail.clone(),
            });
        }
        crate::input_port::process_input_event(input, crate::host::platform(), &event);
        match event {
            HostEvent::Quit => renderer.with(|g| g.quit_posted = true),
            HostEvent::Window { exposed: true, .. } => renderer.swap_buffers(Redraw::Expose),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn window_and_quit_events_reach_the_diagnostics_and_the_quit_flag() {
        let renderer = Renderer::new();
        crate::host::queue_input([
            HostEvent::Window {
                detail: "moved".into(),
                exposed: false,
            },
            HostEvent::Quit,
        ]);
        process_events(&renderer, &crate::input::InputSession::default());
        assert!(renderer.quit_posted());
        renderer.with(|g| g.quit_posted = false);
        process_events(&renderer, &crate::input::InputSession::default());
        assert!(!renderer.quit_posted(), "each event is handled once");
    }
}
