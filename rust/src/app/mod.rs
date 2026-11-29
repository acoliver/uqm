mod runtime;
pub use runtime::run;

use std::sync::Arc;

/// Owns the observer for the full application lifecycle, including finalization.
pub struct Application {
    pub game: uqm_engine::Game,
    observer: Option<Arc<crate::automation::AutomationObserver>>,
}

impl Application {
    pub fn new(
        mut game: uqm_engine::Game,
        observer: Option<Arc<crate::automation::AutomationObserver>>,
    ) -> Self {
        game.world.set_catalog(std::borrow::Cow::Borrowed(
            &uqm_modes::planets::tables::STARMAP_ARRAY,
        ));
        if let Some(sink) = observer
            .as_ref()
            .and_then(|observer| observer.parity_sink())
        {
            game.kernel.install_trace(sink);
        }
        Self { observer, game }
    }

    pub fn install_input(&mut self, input: uqm_engine::input::InputControls) {
        uqm_modes::input::install(
            &mut self.game.kernel,
            input,
            self.observer
                .clone()
                .map(|observer| observer as Arc<dyn uqm_modes::input::InputObserver>),
        );
        self.game
            .kernel
            .install_ship_lifecycle(uqm_engine::battle::services::ShipLifecycle {
                init: crate::game_init::space_resources::init_battle_ships,
                uninit: crate::game_init::space_resources::uninit_ships,
            });
    }

    pub fn observer(&self) -> Option<&Arc<crate::automation::AutomationObserver>> {
        self.observer.as_ref()
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn application_retains_the_catalog_without_publishing_game() {
        let app = Application::new(uqm_engine::Game::new(), None);
        assert!(std::ptr::eq(
            app.game.world.catalog(),
            &uqm_modes::planets::tables::STARMAP_ARRAY,
        ));
        assert!(app.game.world.selected_star().is_none());
    }
}

pub(crate) mod services;

impl uqm_modes::input::InputObserver for crate::automation::AutomationObserver {
    fn observer(self: Arc<Self>) -> Box<dyn uqm_engine::observe::Observer> {
        Box::new(crate::automation::observer::Handle(self))
    }
    fn complete_save_capture(&self, cx: &mut uqm_engine::battle::Cx<'_>) {
        self.complete_save_capture(cx);
    }
}
