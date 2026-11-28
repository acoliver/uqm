//! The acquired prefix of a launch, retired on return and on unwinding.
use crate::mainloop::startup::Prepared;
use uqm_engine::battle::{Battle, Cx};

pub(crate) struct Services<'a> {
    pub platform: &'static dyn uqm_engine::host::Platform,
    pub game: &'a mut uqm_engine::Game,
    pub prepared: Option<Prepared>,
    pub thread: bool,
    pub display: bool,
    pub input: bool,
    pub audio: bool,
    pub kernel: bool,
}

impl<'a> Services<'a> {
    pub fn new(game: &'a mut uqm_engine::Game) -> Self {
        Self {
            platform: uqm_engine::host::platform(),
            game,
            prepared: None,
            thread: false,
            display: false,
            input: false,
            audio: false,
            kernel: false,
        }
    }

    fn retire_kernel(&mut self) {
        if std::mem::take(&mut self.kernel) {
            let mut battle = Battle::new();
            let mut cx = Cx::new(
                &mut battle,
                &mut self.game.world,
                &mut self.game.kernel,
                uqm_engine::math::random,
            );
            crate::game_init::cleanup::uninit_game_kernel(&mut cx);
            uqm_content::ships::master_native::engine::free(cx.world, cx.kernel);
            crate::game_init::cleanup::free_kernel(cx.kernel);
            cx.kernel.retire_run_content();
            #[cfg(test)]
            crate::mainloop::launch_probe::record(
                crate::mainloop::launch_probe::Event::KernelRetired,
            );
        }
    }

    pub fn finish(&mut self) -> Result<(), String> {
        if !self.thread {
            return Ok(());
        }
        #[cfg(test)]
        crate::mainloop::launch_probe::record(
            crate::mainloop::launch_probe::Event::TeardownStarted,
        );
        self.retire_kernel();
        let audio_result = if std::mem::take(&mut self.audio) {
            let result = uqm_engine::sound::audio_init::uninit_audio().map_err(|e| e.to_string());
            #[cfg(test)]
            crate::mainloop::launch_probe::record(
                crate::mainloop::launch_probe::Event::AudioUninitReturned,
            );
            result
        } else {
            Ok(())
        };
        if std::mem::take(&mut self.input) {
            uqm_engine::input_port::sdl_input::uninit_input();
            #[cfg(test)]
            crate::mainloop::launch_probe::record(
                crate::mainloop::launch_probe::Event::InputUninitReturned,
            );
        }
        self.game.kernel.clear_save_slots();
        // Movie audio can be started lazily. Join it before releasing any device.
        let device_result = self.platform.audio().shutdown();
        if std::mem::take(&mut self.display) {
            uqm_engine::graphics::present::uninit_graphics();
            #[cfg(test)]
            crate::mainloop::launch_probe::record(
                crate::mainloop::launch_probe::Event::GraphicsUninitReturned,
            );
        }
        self.platform.dispatch().clear();
        #[cfg(test)]
        crate::mainloop::launch_probe::record(
            crate::mainloop::launch_probe::Event::DispatchClearReturned,
        );
        self.prepared.take();
        uqm_engine::threading::uninit_game_thread();
        self.thread = false;
        #[cfg(test)]
        crate::mainloop::launch_probe::record(
            crate::mainloop::launch_probe::Event::ThreadRetirementReturned,
        );
        audio_result.and(device_result)
    }
}

impl Drop for Services<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.finish() {
            eprintln!("Service finalization failed: {error}");
        }
    }
}
