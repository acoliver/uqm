pub fn game() -> uqm_engine::Game {
    let mut application = uqm_rust::app::Application::new(uqm_engine::Game::new(), None);
    application.install_input(Default::default());
    application.game
}
