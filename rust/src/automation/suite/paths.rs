use super::Domain;

// Longest-prefix first, so a specific rule wins over a general one.
pub(super) const RULES: &[(&str, &[Domain])] = &[
    ("rust/src/automation/", &[]), // harness: affects everything, handled below
    (
        "rust/crates/modes/src/comm/",
        &[Domain::CommunicationChoices],
    ),
    (
        "rust/crates/modes/src/planets/",
        &[Domain::NavigationOrbitScan, Domain::PlanetSideResults],
    ),
    ("rust/crates/modes/src/battle/", &[Domain::BattleOutcomes]),
    ("rust/crates/engine/src/battle/", &[Domain::BattleOutcomes]),
    ("rust/crates/content/src/ships/", &[Domain::BattleOutcomes]),
    (
        "rust/crates/content/src/comm/",
        &[Domain::CommunicationChoices],
    ),
    (
        "rust/crates/modes/src/planet_side/",
        &[Domain::PlanetSideResults],
    ),
    ("rust/src/savegame/", &[Domain::SaveLoad]),
    ("rust/crates/save/src/", &[Domain::SaveLoad]),
    (
        "rust/crates/modes/src/mainloop/restart_menu/",
        &[Domain::BootMenu, Domain::Quit],
    ),
    ("rust/crates/modes/src/starbase/", &[Domain::Starbase]),
    ("rust/scripts/", &[]), // scenarios themselves: run everything
];

/// Which domains a changed source path can affect.
///
/// The mapping is deliberately coarse. A path that maps to nothing is not
/// assumed harmless: [`super::select_for_changed_paths`] answers with the complete
/// required suite, because an unmapped path is a path nobody has reasoned
/// about, and guessing it is safe is how a regression ships.
#[must_use]
pub fn domains_for_path(path: &str) -> &'static [Domain] {
    RULES
        .iter()
        .filter(|(prefix, _)| path.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .map_or(&[], |(_, domains)| *domains)
}

/// Whether a path is mapped at all.
#[must_use]
pub fn path_is_mapped(path: &str) -> bool {
    !domains_for_path(path).is_empty()
}
