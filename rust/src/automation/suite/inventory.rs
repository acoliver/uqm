//! Shared identity checks for gameplay, exact parity and native selection.
use super::MATRIX;
use std::{collections::BTreeSet, path::Path};

/// Validate the checked-in scenario identities against the scripts directory.
pub fn validate_inventory(scripts: &Path) -> Result<(), String> {
    let inventory = unique(MATRIX.iter().map(|row| row.scenario))?;
    for entry in scripts.read_dir().map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let name = path.file_stem().and_then(|name| name.to_str());
            if !name.is_some_and(|name| inventory.contains(name)) {
                return Err(format!("unclassified scenario {}", path.display()));
            }
        }
    }
    validate_scenario_view(scripts, inventory)
}

/// Each view must refer to real, distinct inventory entries without sharing
/// its independent gameplay, exact replay or OS screenshot obligations.
pub fn validate_scenario_view<'a>(
    scripts: &Path,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), String> {
    for name in unique(names)? {
        if !MATRIX.iter().any(|row| row.scenario == name) {
            return Err(format!("unclassified scenario {name}"));
        }
        if !scripts.join(format!("{name}.json")).is_file() {
            return Err(format!("missing scenario {name}"));
        }
    }
    Ok(())
}

fn unique<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<BTreeSet<&'a str>, String> {
    let mut result = BTreeSet::new();
    for name in names {
        if !result.insert(name) {
            return Err(format!("duplicate scenario {name}"));
        }
    }
    Ok(result)
}

#[test]
fn view_rejects_missing_duplicate_and_unclassified_scenarios() {
    let root = tempfile::tempdir().unwrap();
    let check = |names| validate_scenario_view(root.path(), names).unwrap_err();
    assert!(check(vec!["main-menu-v1"]).contains("missing"));
    assert!(check(vec!["main-menu-v1", "main-menu-v1"]).contains("duplicate"));
    std::fs::write(root.path().join("unregistered.json"), b"{}").unwrap();
    assert!(check(vec!["unregistered"]).contains("unclassified"));
}
