use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

fn launch(root: &Path, arguments: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_uqm"))
        .args(arguments)
        .current_dir(root)
        .env("HOME", root)
        .env("SDL_VIDEODRIVER", "uqm-intentionally-unavailable")
        .env("RUST_LOG", "debug")
        .env_remove("UQM_CONFIG_DIR")
        .env_remove("UQM_SAVE_DIR")
        .env_remove("UQM_MELEE_DIR")
        .output()
}

#[test]
fn help_version_and_invalid_options_do_not_create_files_or_start_sdl() {
    for (arguments, status, text) in [
        (vec!["--help"], 0, "--contentdir"),
        (vec!["--version"], 0, env!("CARGO_PKG_VERSION")),
        (vec!["--uqm-invalid-option"], 1, "Invalid option"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut args = arguments;
        args.extend(["--configdir=config", "--logfile=stderr.log"]);
        let output = launch(root.path(), &args).unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(combined.contains(text), "{combined}");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

#[test]
fn content_check_reads_only_content_even_with_a_logfile_option() {
    let root = tempfile::tempdir().unwrap();
    let content = root.path().join("content");
    std::fs::create_dir(&content).unwrap();
    std::fs::write(content.join("version"), b"0.8.0\n").unwrap();
    std::fs::create_dir(content.join("packages")).unwrap();
    let mut archive = zip::ZipWriter::new(
        std::fs::File::create(content.join("packages/uqm-0.8.0-content.uqm")).unwrap(),
    );
    archive
        .start_file("uqm.rmp", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive
        .write_all(b"fixture = STRTAB:fixture.txt\n")
        .unwrap();
    archive.finish().unwrap();
    let output = launch(
        root.path(),
        &[
            "--check-content",
            "--contentdir=content",
            "--configdir=config",
            "--logfile=stderr.log",
        ],
    )
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Content OK"));
    assert!(!root.path().join("config").exists());
    assert!(!root.path().join("stderr.log").exists());
    assert!(!root.path().join("rust-bridge.log").exists());
    assert_eq!(std::fs::read(content.join("version")).unwrap(), b"0.8.0\n");
}

#[test]
fn failed_display_admission_reports_nonzero_and_keeps_one_log_destination() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("content")).unwrap();
    std::fs::write(root.path().join("content/version"), b"0.8.0\n").unwrap();
    let output = launch(
        root.path(),
        &[
            "--contentdir=content",
            "--configdir=config",
            "--logfile=stderr.log",
        ],
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let log = std::fs::read_to_string(root.path().join("stderr.log")).unwrap();
    assert!(log.contains("argv[0]"), "{log}");
    assert!(log.contains("video subsystem"), "{log}");
    assert!(!root.path().join("rust-bridge.log").exists());
    for directory in ["config", "config/save", "config/teams"] {
        assert!(root.path().join(directory).is_dir());
    }
}

#[test]
fn a_logfile_open_failure_precedes_directory_and_device_acquisition() {
    let root = tempfile::tempdir().unwrap();
    let output = launch(
        root.path(),
        &["--configdir=config", "--logfile=missing/log"],
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Logging setup failed"));
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}
