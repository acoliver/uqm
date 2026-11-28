use super::{install_content, run_script};
use std::{error::Error, path::Path};

#[test]
fn load_picker_cancel_reenters_the_production_restart_menu() -> Result<(), Box<dyn Error>> {
    let temporary = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&temporary)?;
    let root = tempfile::Builder::new()
        .prefix("replay-reentry-")
        .tempdir_in(temporary)?;
    install_content(root.path())?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/restart-load-cancel-prep-v1.json");
    let summary = run_script(root.path(), &script, "cancel", false)?;
    assert_eq!(summary["completed"], true, "{summary}");
    assert_eq!(summary["final_activity"], 0, "{summary}");

    let run = root.path().join("cancel");
    let log = std::fs::read_to_string(run.join("game.log"))?;
    let picker = "RUST_PICKER: enter saving=0 main_menu=1 activity=0x4";
    assert_eq!(
        log.lines().filter(|line| line.ends_with(picker)).count(),
        1,
        "{log}"
    );
    let cancellations: Vec<_> = log
        .lines()
        .filter(|line| line.contains("RUST_PICKER: action=Cancel "))
        .collect();
    assert_eq!(cancellations.len(), 1, "{log}");
    assert!(cancellations[0].ends_with("activity=0x4"), "{log}");
    assert!(!log.contains("RUST_PICKER: exit=load_success"), "{log}");

    let trace = std::fs::read_to_string(run.join("automation/trace.jsonl"))?;
    let mut boundaries = Vec::new();
    for line in trace.lines() {
        let record: serde_json::Value = serde_json::from_str(line)?;
        match record["kind"].as_str() {
            Some("readiness") if record["readiness"]["subject"] == "main_menu" => {
                assert_eq!(
                    record["readiness"]["observation"],
                    "restart_menu_first_frame_initialized"
                );
                boundaries.push("ready");
            }
            Some("seed_application") if record["seed_application"]["domain"] == "new_game" => {
                assert_eq!(record["seed_application"]["seed"], 42);
                boundaries.push("accepted_start");
            }
            Some("semantic_assertion") if record["label"] == "activity_assertion_passed" => {
                assert_eq!(record["activity"]["word"], 0);
                assert_eq!(record["activity"]["mask"], 65535);
                assert_eq!(record["activity"]["equals"], 0);
                assert_eq!(record["activity"]["passed"], true);
                boundaries.push("reentered_menu");
            }
            Some("run_end") => {
                assert_eq!(record["terminal_reason"], "success");
                boundaries.push("terminal");
            }
            _ => {}
        }
    }
    assert_eq!(
        boundaries,
        [
            "ready",
            "accepted_start",
            "ready",
            "reentered_menu",
            "terminal"
        ]
    );
    Ok(())
}
