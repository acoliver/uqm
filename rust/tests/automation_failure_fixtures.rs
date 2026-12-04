//! Failure fixtures using the production supervisor and owned-process scan.
#![forbid(unsafe_code)]

use std::process::Command;
use std::time::Duration;

use uqm_platform::os as sys;
use uqm_rust::automation::child_session::{
    capture_identity, command_executable_digest, record_owned_process, scan_stale_owned_process,
    ChildSession, ChildSessionConfig, StaleProcessScan,
};
fn config(root: &std::path::Path) -> ChildSessionConfig {
    ChildSessionConfig {
        stdout_log: root.join("out.log"),
        stderr_log: root.join("err.log"),
        stdout_budget: 1 << 20,
        stderr_budget: 1 << 20,
        timeout: Duration::from_secs(30),
        grace: Duration::from_millis(500),
        executable_digest: command_executable_digest(&Command::new("/bin/sh"))
            .unwrap_or_else(|error| panic!("shell digest: {error}")),
    }
}

fn process_is_live(pid: u32) -> bool {
    let Ok(pid) = sys::Pid::try_from(pid) else {
        return false;
    };
    uqm_platform::os::process::exists(pid).unwrap_or(false)
}

#[test]
fn a_child_that_dies_by_signal_is_recorded_as_a_crash_not_an_exit() {
    let root = tempfile::tempdir().expect("tempdir");
    let mut command = Command::new("/bin/sh");
    // The child crashes itself. Nothing in the supervisor asked it to stop.
    command.args(["-c", "kill -SEGV $$"]);

    let receipt = ChildSession::spawn(command, config(root.path()))
        .expect("spawn")
        .finish()
        .expect("a crash is a completed observation, not a supervision failure");

    assert_eq!(
        receipt.signal,
        Some(sys::SIGSEGV),
        "the terminating signal must be reported"
    );
    assert_eq!(
        receipt.exit_code, None,
        "a signalled process has no exit code to report"
    );
    assert!(
        !receipt.term_sent && !receipt.kill_sent,
        "the supervisor must not claim credit for a self-inflicted crash"
    );
    assert!(receipt.orphan_check_passed, "the group must still be empty");
    assert!(!process_is_live(receipt.identity.pid));
}

#[test]
fn a_previous_runs_live_process_is_reclaimed_before_the_next_run_starts() {
    let parent = tempfile::tempdir().expect("tempdir");
    let run_root = parent.path().join("output");
    std::fs::create_dir(&run_root).expect("create run root");

    // Stand in for a previous run that exited without reaping its child.
    let mut leftover = Command::new("/bin/sleep")
        .arg("120")
        .spawn()
        .expect("spawn leftover");
    let digest = command_executable_digest(&Command::new("/bin/sleep")).expect("sleep digest");
    let identity = capture_identity(leftover.id(), &digest).expect("capture leftover identity");
    record_owned_process(&run_root, &identity).expect("record the leftover");
    assert!(
        process_is_live(identity.pid),
        "the leftover must be running"
    );

    let scan = scan_stale_owned_process(&run_root, Duration::from_secs(5))
        .expect("a verified leftover is reclaimable");
    assert!(scan.proves_absence());

    match scan {
        StaleProcessScan::Reclaimed {
            identity: reclaimed,
            ..
        } => assert_eq!(reclaimed, identity),
        other => panic!("expected the leftover to be reclaimed, got {other:?}"),
    }

    let status = leftover.wait().expect("reap the reclaimed leftover");
    assert!(!status.success(), "it was signalled, not asked to exit");
    assert!(!process_is_live(identity.pid));
}
