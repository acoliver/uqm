//! UQM (Ur-Quan Masters) -- Rust-owned main entry point.
//!
//! @plan PLAN-20260707-BINARY-INVERSION.P05
//!
//! When built with RUST_OWNS_MAIN, this binary is the process entry point.
//! It calls the C init sequence, runs the game loop on the main thread
//! (no separate game thread), and tears down subsystems on exit.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use uqm_rust::mainloop::logging;
use uqm_rust::mainloop::options;

fn main() -> ExitCode {
    ExitCode::from(run() as u8)
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let parsed = options::parse(&args);
    if parsed.parse_error {
        eprintln!("Invalid option. Run with -h to see the allowed arguments.");
        return 1;
    }
    match parsed.run_mode {
        options::RunMode::Version => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        options::RunMode::Usage => {
            println!("{}", options::build_command().render_long_help());
            return 0;
        }
        options::RunMode::CheckContent => {
            uqm_platform::install(false);
            return match uqm_rust::mainloop::content::check(parsed.content_dir.as_deref()) {
                Ok(path) => {
                    println!("Content OK: {}", path.display());
                    0
                }
                Err(error) => {
                    eprintln!("Content check failed: {error:#}");
                    1
                }
            };
        }
        options::RunMode::Normal => {}
    }
    if let Err(error) = logging::init(parsed.log_file.as_deref()) {
        eprintln!("Logging setup failed: {error}");
        return 1;
    }
    uqm_platform::install(parsed.replay.is_some());
    let status = launch(&args, &parsed);
    if let Err(error) = logging::finish() {
        eprintln!("Log finalization failed: {error}");
        return 1;
    }
    status
}

fn launch(args: &[String], parsed: &options::ParsedOptions) -> i32 {
    // The frame loop runs on this thread; see threading::qos. Declared after
    // argument handling so --version, --help and --check-content stay inert.
    #[cfg(target_os = "macos")]
    uqm_platform::qos::declare_game_thread_interactive();

    // Automation setup: validate before run_uqm (REQ-MODE-001)
    let mut auto_opts = uqm_rust::automation::AutomationOptions {
        script_path: parsed.automation_script.clone(),
        output_dir: parsed.automation_output.clone(),
    };
    if let Some(scenario) = &parsed.replay {
        if parsed.native_window_proof.is_some() {
            eprintln!("Replay cannot be combined with native-window proof.");
            return 1;
        }
        let path = std::path::PathBuf::from(scenario);
        let path = if path.is_file() {
            path
        } else {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("scripts")
                .join(format!("{scenario}.json"))
        };
        auto_opts.script_path = Some(path.to_string_lossy().into_owned());
        if auto_opts.output_dir.is_none() {
            let output = parsed.replay_summary.as_ref().map_or_else(
                || std::path::PathBuf::from("tmp/replay"),
                |path| std::path::PathBuf::from(path).with_extension("artifacts"),
            );
            auto_opts.output_dir = Some(output.to_string_lossy().into_owned());
        }
    }

    let game = uqm_engine::Game::new();
    let input = uqm_engine::input::InputControls::default();
    let observer = match setup_observer(
        &auto_opts,
        parsed.native_window_proof.as_deref(),
        game.world.activity_control(),
        input.clone(),
        game.kernel.configuration.clone(),
    ) {
        Ok(observer) => observer,
        Err(error) => {
            eprintln!("Automation setup failed: {error}");
            return 1;
        }
    };
    let mut application = uqm_rust::app::Application::new(game, observer);

    application.install_input(input);
    let exit_code = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        uqm_rust::app::run(&mut application, args, parsed)
    }))
    .unwrap_or(1);
    let observer = application.observer().cloned();
    let exit_code = finish_automation(
        observer.as_deref(),
        exit_code,
        parsed.replay_summary.as_deref(),
    );
    exit_code
}

fn setup_observer(
    auto_opts: &uqm_rust::automation::AutomationOptions,
    native_window_proof: Option<&str>,
    activity: uqm_engine::world::activity::ActivityControl,
    input: uqm_engine::input::InputControls,
    configuration: uqm_engine::configuration::Configuration,
) -> Result<Option<std::sync::Arc<uqm_rust::automation::AutomationObserver>>, String> {
    // Build capabilities resolved from build.vars at compile time
    let caps = uqm_rust::automation::BuildCapabilities::from_flags(&[
        ("RUST_OWNS_MAIN", true),
        ("USE_RUST_THREADS", true),
        ("USE_RUST_GFX", true),
        ("USE_RUST_COMM", true),
        ("USE_RUST_RESTART", true),
    ]);

    match uqm_rust::automation::setup_automation(auto_opts, &caps) {
        Ok(Some(setup)) => {
            #[cfg(feature = "debug-process")]
            if let Some(config) = native_window_proof {
                if let Err(error) = uqm_rust::automation::activate_native_window_proof(
                    std::path::Path::new(config),
                    &setup.output_root,
                ) {
                    return Err(format!("Native-window proof setup failed: {error}"));
                }
            }
            // Active automation validated — initialize the coordinator.
            Ok(Some(uqm_rust::automation::AutomationObserver::new(
                setup.script,
                setup.output_root,
                activity,
                input,
                configuration,
            )))
        }
        Ok(None) => {
            if native_window_proof.is_some() {
                return Err("Native-window proof requires active automation.".into());
            }
            // Inactive — proceed normally
            Ok(None)
        }
        Err(e) => Err(e.to_string()),
    }
}

fn finish_automation(
    observer: Option<&uqm_rust::automation::AutomationObserver>,
    exit_code: i32,
    replay_summary: Option<&str>,
) -> i32 {
    // Finalize automation after teardown and propagate its terminal/evidence status.
    let exit_code = match observer.map_or(Ok(exit_code), |observer| observer.finalize(exit_code)) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("Automation finalization failed: {error}");
            1
        }
    };

    if let Some(path) = replay_summary {
        if let Err(error) = observer
            .ok_or("replay coordinator not initialized".to_string())
            .and_then(|observer| observer.write_replay_summary(std::path::Path::new(path)))
        {
            eprintln!("Replay summary failed: {error}");
            return 1;
        }
    }
    exit_code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observer(
        output: &std::path::Path,
    ) -> (
        uqm_engine::World,
        std::sync::Arc<uqm_rust::automation::AutomationObserver>,
    ) {
        let source = br#"{"version":1,"name":"launch-finalizer","steps":[{"action":"finish"}],"budgets":{"max_input_ticks":10,"max_presentations":10,"max_wallclock_seconds":60}}"#;
        let script = uqm_rust::automation::validate_script(
            uqm_rust::automation::parse_script(source, "launch.json").unwrap(),
            "launch.json",
        )
        .unwrap();
        let world = uqm_engine::World::new();
        let observer = uqm_rust::automation::AutomationObserver::new(
            script,
            output.into(),
            world.activity_control(),
            Default::default(),
            Default::default(),
        );
        (world, observer)
    }

    #[test]
    fn aborted_observation_reaches_the_finalizer_and_cannot_return_success() {
        let output = tempfile::tempdir().unwrap();
        let (world, observer) = observer(output.path());
        world
            .activity_control()
            .raise_flags(uqm_rust::mainloop::types::activity_flags::CHECK_ABORT);
        assert_ne!(finish_automation(Some(&observer), 0, None), 0);
        assert!(observer.finalize(0).unwrap_err().contains("more than once"));
        let receipt: serde_json::Value = serde_json::from_slice(
            &std::fs::read(output.path().join("teardown-complete.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(receipt["runtime_finalized"], true);
        assert_eq!(receipt["callbacks_quiescent"], true);
        assert_eq!(receipt["trace_durable"], true);
    }

    #[test]
    fn failed_evidence_cannot_return_the_successful_game_status() {
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("output");
        std::fs::write(&output, b"a file cannot hold evidence").unwrap();
        let (_world, observer) = observer(&output);
        assert_eq!(finish_automation(Some(&observer), 0, None), 1);
        assert_eq!(
            std::fs::read(output).unwrap(),
            b"a file cannot hold evidence"
        );
    }
}
