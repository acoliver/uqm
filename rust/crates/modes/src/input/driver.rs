//! Native admission and pacing shared by application and fixture composition.

use super::frame::{notify_present, PresentationBoundary};
use super::live::*;

fn run_loop(reset: bool, step: &mut InputLoop<'_, '_, '_, '_>) {
    let controls = step.input;
    controls.assert_live();
    if reset {
        flush_input(controls);
    }
    let renderer = step.cx.kernel.renderer.clone();
    (step.present)(&renderer, PresentationBoundary::LoopEntry);
    loop {
        uqm_engine::host::process_async(&renderer);
        uqm_engine::graphics::events::process_events(&renderer, controls);
        if process_utility_keys(&renderer, controls) {
            step.cx
                .world
                .activity_control()
                .raise_flags(uqm_engine::world::activity::activity_flags::CHECK_ABORT);
            if !step.frame.handles_utility_abort() {
                break;
            }
        }
        super::yield_input_loop(|| {
            uqm_engine::graphics::events::process_events(&renderer, controls);
            uqm_engine::threading::yield_task();
        });
        if step
            .input(uqm_engine::observe::InputView::BeforeUpdate)
            .stop
        {
            break;
        }
        if step.frame.samples_controls_automatically() {
            update_input_state(step.cx, controls);
            let activity = step.cx.world.activity();
            if step
                .input(uqm_engine::observe::InputView::AfterUpdate(activity))
                .stop
            {
                break;
            }
            step.play_menu_sound();
        }
        step.input_hook();
        let keep = step.frame();
        if !step.complete(keep) {
            break;
        }
    }
    if reset {
        flush_input(controls);
    }
}

/// The abort and fullscreen utility keys, applied after immediate input is sampled.
fn process_utility_keys(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    input: &uqm_engine::input::InputSession,
) -> bool {
    use uqm_engine::input::frames::{KEY_ABORT, KEY_FULLSCREEN};
    let state = input.immediate();
    if state.menu[KEY_ABORT as usize] != 0 {
        return true;
    }
    if state.menu[KEY_FULLSCREEN as usize] != 0 {
        flush_input(input);
        renderer.toggle_fullscreen();
    }
    false
}

struct InputLoop<'a, 'b, 'c, 'd> {
    cx: &'a mut uqm_engine::battle::Cx<'b>,
    io: &'a mut uqm_engine::observe::Io<'c>,
    frame: &'a mut (dyn uqm_engine::input::Frame + 'd),
    input: &'a uqm_engine::input::InputSession,
    automation: Option<&'a dyn InputObserver>,
    present: fn(&uqm_engine::graphics::renderer::Renderer, PresentationBoundary),
}

impl InputLoop<'_, '_, '_, '_> {
    fn input(&mut self, view: uqm_engine::observe::InputView) -> uqm_engine::observe::Injected {
        let injected = self.frame.admit(self.cx, self.io, view);
        if let Some(observer) = self.automation {
            observer.complete_save_capture(self.cx);
        }
        injected
    }

    fn play_menu_sound(&mut self) {
        let flags = menu_sound_flags(&self.input.pulsed());
        let (first, second) = self.input.menu_sounds();
        if flags & (first | second) != 0 {
            if let Some(bank) = self.cx.kernel.menu_sound_bank() {
                let index = u16::from(flags & second != 0);
                crate::ui::settings::play_loaded_sound(
                    self.cx.world,
                    &bank.clip(index),
                    0,
                    uqm_engine::sound::types::SoundPosition::non_positional(),
                    0,
                    0,
                );
            }
        }
    }

    fn input_hook(&mut self) {
        if self
            .cx
            .present_input_background(self.input.now().0, self.io)
        {
            return;
        }
        let callback = self.input.callback();
        if let Some(callback) = callback {
            let io = &mut self.io;
            let controls = self.input.controls();
            callback.call(&mut |view| io.observer.checkpoint(&view), controls);
        }
    }

    fn frame(&mut self) -> bool {
        self.frame.frame(self.cx, self.io)
    }

    fn complete(&mut self, keep: bool) -> bool {
        (self.present)(
            &self.cx.kernel.renderer,
            PresentationBoundary::CallbackComplete,
        );
        self.io.observer.simulation(self.cx, "input-loop");
        keep
    }
}

pub trait InputObserver {
    fn observer(self: std::sync::Arc<Self>) -> Box<dyn uqm_engine::observe::Observer>;
    fn complete_save_capture(&self, cx: &mut uqm_engine::battle::Cx<'_>);
}

pub struct NativeInputRuntime {
    observer: Option<std::sync::Arc<dyn InputObserver>>,
    input: uqm_engine::input::InputSession,
    present: fn(&uqm_engine::graphics::renderer::Renderer, PresentationBoundary),
}

impl NativeInputRuntime {
    pub fn new(
        observer: Option<std::sync::Arc<dyn InputObserver>>,
        controls: uqm_engine::input::InputControls,
        configuration: uqm_engine::configuration::Configuration,
    ) -> Self {
        Self {
            observer,
            input: uqm_engine::input::InputSession::new(controls, configuration),
            present: notify_present,
        }
    }
}

impl NativeInputRuntime {
    /// Supply the host's publication boundary without replacing frame admission.
    pub fn with_presentation(
        mut self,
        present: fn(&uqm_engine::graphics::renderer::Renderer, PresentationBoundary),
    ) -> Self {
        self.present = present;
        self
    }
}

impl uqm_engine::input::InputRuntime for NativeInputRuntime {
    fn input(&self) -> &uqm_engine::input::InputSession {
        &self.input
    }

    fn observer(&self) -> Box<dyn uqm_engine::observe::Observer> {
        match &self.observer {
            Some(observer) => observer.clone().observer(),
            None => Box::new(uqm_engine::observe::Unobserved),
        }
    }

    fn yield_poll(&self, cx: &mut uqm_engine::battle::Cx<'_>) {
        uqm_engine::input::InputRuntime::process_async(self, &cx.kernel.renderer);
        uqm_engine::graphics::events::process_events(&cx.kernel.renderer, &self.input);
        uqm_engine::threading::yield_task();
    }

    fn yield_task(&self, cx: &mut uqm_engine::battle::Cx<'_>) {
        uqm_engine::graphics::events::process_events(&cx.kernel.renderer, &self.input);
        uqm_engine::threading::yield_task();
    }

    fn sleep(&self, cx: &mut uqm_engine::battle::Cx<'_>, ticks: u32) {
        uqm_engine::threading::pacing::linked::sleep_thread(
            &cx.kernel.renderer,
            &self.input,
            ticks,
        );
    }

    fn sleep_until(&self, cx: &mut uqm_engine::battle::Cx<'_>, deadline: u32) {
        uqm_engine::threading::pacing::linked::sleep_thread_until(
            &cx.kernel.renderer,
            &self.input,
            deadline,
        );
    }

    fn flush(&self) {
        flush_input(&self.input);
    }

    fn confirm_exit(&self, cx: &mut uqm_engine::battle::Cx<'_>) -> bool {
        confirm_exit(cx, &self.input) != 0
    }

    fn update(&self, cx: &mut uqm_engine::battle::Cx<'_>) {
        update_input_state(cx, &self.input);
    }

    fn run(
        &self,
        cx: &mut uqm_engine::battle::Cx<'_>,
        io: &mut uqm_engine::observe::Io<'_>,
        reset: bool,
        frame: &mut dyn uqm_engine::input::Frame,
    ) {
        run_loop(
            reset,
            &mut InputLoop {
                cx,
                io,
                frame,
                input: &self.input,
                automation: self.observer.as_deref(),
                present: self.present,
            },
        );
    }

    fn battle_input(&self, input: &uqm_engine::battle::input::InputContext) -> u8 {
        self.input.current_battle_input(input.player())
    }
}
