//! Native fixtures use the same input installation as Application::install_input.

pub(crate) fn native_game() -> uqm_engine::Game {
    let mut game = uqm_engine::Game::new();
    crate::input::install(&mut game.kernel, Default::default(), None);
    game
}

#[test]
fn native_fixture_installs_independent_input_owners_before_any_display() {
    let first = native_game();
    let second = native_game();
    let input = first.kernel.input_runtime();
    let other = second.kernel.input_runtime();
    input.input().set_menu_key(0, true);
    assert_ne!(input.input().immediate().menu[0], 0);
    assert_eq!(other.input().immediate().menu[0], 0);
    let original = other.input().preferences().menu;
    first
        .kernel
        .configuration
        .update_preferences(|prefs| prefs.menu = original ^ 1);
    assert_eq!(input.input().preferences().menu, original ^ 1);
    assert_eq!(other.input().preferences().menu, original);
}
