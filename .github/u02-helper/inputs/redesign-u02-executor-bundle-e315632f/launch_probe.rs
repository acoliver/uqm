//! Test-only observations on the real application launch path.
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::thread::{self, ThreadId};
use uqm_engine::host::{FileStat, FileStream, Files};
use uqm_engine::io::{zip_reader::Disk, Dir};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    ThreadAcquired,
    DirectoriesPrepared,
    DisplayAcquired,
    InputAcquireStarted,
    PreparedAdmitted,
    AudioAcquireStarted,
    KernelAdmissionStarted,
    TeardownStarted,
    InputUninitReturned,
    AudioUninitReturned,
    GraphicsUninitReturned,
    DispatchClearReturned,
    MountOwnersRetired,
    ThreadRetirementReturned,
}

struct Probe {
    fail_once: bool,
    mount_disk: Option<Weak<ObservedDisk>>,
    events: Vec<(Event, ThreadId)>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Probe>> = const { RefCell::new(None) };
}

pub(crate) fn record(event: Event) {
    ACTIVE.with(|active| {
        if let Some(probe) = active.borrow_mut().as_mut() {
            probe.events.push((event, thread::current().id()));
        }
    });
}

// Every real mount table and directory snapshot retains this forwarding disk.
// The probe keeps only a Weak, so it cannot extend their lifetime.
struct ObservedDisk(Disk);

impl Files for ObservedDisk {
    fn open_read(&self, path: &Path) -> std::io::Result<FileStream> {
        self.0.open_read(path)
    }
    fn open_write(&self, path: &Path) -> std::io::Result<FileStream> {
        self.0.open_write(path)
    }
    fn remove(&self, path: &Path) -> std::io::Result<()> {
        self.0.remove(path)
    }
    fn list(&self, path: &Path) -> std::io::Result<Vec<String>> {
        self.0.list(path)
    }
    fn stat(&self, path: &Path) -> std::io::Result<FileStat> {
        self.0.stat(path)
    }
}

impl Drop for ObservedDisk {
    fn drop(&mut self) {
        record(Event::MountOwnersRetired);
    }
}

pub(crate) fn observe_disk(disk: Disk) -> Disk {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(probe) = active.as_mut() else {
            return disk;
        };
        assert!(probe.mount_disk.is_none(), "mount disk already observed");
        let disk = Arc::new(ObservedDisk(disk));
        probe.mount_disk = Some(Arc::downgrade(&disk));
        disk
    })
}

pub(crate) fn directories_prepared(content: &Dir, config: &Dir, saves: &Dir, teams: &Dir) {
    ACTIVE.with(|active| {
        if let Some(probe) = active.borrow().as_ref() {
            assert!(probe.mount_disk.as_ref().unwrap().upgrade().is_some());
            assert_eq!(content.read(Path::new("version")).unwrap(), b"0.8.0\n");
            for directory in [config, saves, teams] {
                assert!(directory.stat(Path::new("")).unwrap().is_dir);
            }
        }
    });
    record(Event::DirectoriesPrepared);
}

pub(crate) fn fail_after_display() -> bool {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(probe) = active.as_mut() else {
            return false;
        };
        assert!(uqm_engine::graphics::present::has_display());
        assert!(probe.mount_disk.as_ref().unwrap().upgrade().is_some());
        probe
            .events
            .push((Event::DisplayAcquired, thread::current().id()));
        std::mem::take(&mut probe.fail_once)
    })
}

struct Scope;

impl Scope {
    fn arm() -> Self {
        ACTIVE.with(|active| {
            let mut active = active.borrow_mut();
            assert!(active.is_none(), "launch probe already armed");
            *active = Some(Probe {
                fail_once: true,
                mount_disk: None,
                events: Vec::new(),
            });
        });
        Self
    }

    fn events(&self) -> Vec<Event> {
        ACTIVE.with(|active| {
            let active = active.borrow();
            let probe = active.as_ref().unwrap();
            assert!(!probe.fail_once, "display checkpoint was not reached");
            assert!(probe
                .events
                .iter()
                .all(|(_, owner)| *owner == thread::current().id()));
            probe.events.iter().map(|(event, _)| *event).collect()
        })
    }

    fn assert_mounts_retired(&self) {
        ACTIVE.with(|active| {
            let active = active.borrow();
            let probe = active.as_ref().unwrap();
            assert!(
                probe.mount_disk.as_ref().unwrap().upgrade().is_none(),
                "a real mount table or directory snapshot still retains the disk"
            );
        });
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        ACTIVE.with(|active| *active.borrow_mut() = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{run, Application};
    use crate::mainloop::options::ParsedOptions;
    use uqm_engine::{graphics::present, Game};

    const CHILD: &str = "UQM_U02_LAUNCH_PROBE_CHILD";

    fn isolate(test: &str, ignored: bool) -> bool {
        if std::env::var(CHILD).as_deref() == Ok(test) {
            return false;
        }
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp");
        let root = tempfile::Builder::new()
            .prefix("u02-launch-probe-")
            .tempdir_in(directory)
            .unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", test, "--nocapture", "--test-threads=1"]);
        if ignored {
            child.arg("--ignored");
        }
        let output = child
            .current_dir(root.path())
            .env(CHILD, test)
            .env("HOME", root.path())
            .env("SDL_VIDEODRIVER", "dummy")
            .env_remove("UQM_CONFIG_DIR")
            .env_remove("UQM_SAVE_DIR")
            .env_remove("UQM_MELEE_DIR")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child {}\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        true
    }

    fn launch() -> (i32, Scope, Application) {
        uqm_platform::install(false);
        let root = std::env::current_dir().unwrap();
        let content = root.join("content");
        std::fs::create_dir(&content).unwrap();
        std::fs::write(content.join("version"), "0.8.0\n").unwrap();
        let options = ParsedOptions {
            config_dir: Some(root.join("config").to_str().unwrap().into()),
            content_dir: Some(content.to_str().unwrap().into()),
            resolution_width: 320,
            resolution_height: 240,
            scaler: 0,
            ..Default::default()
        };
        let mut application = Application::new(Game::new(), None);
        application.install_input(uqm_engine::input::InputControls::default());
        assert!(!present::has_display());
        let scope = Scope::arm();
        let status = run(&mut application, &["uqm".into()], &options);
        // No fixture cleanup: observe the ordinary app return before child exit.
        (status, scope, application)
    }

    fn assert_directories_survive() {
        let root = std::env::current_dir().unwrap();
        for directory in ["content", "config", "config/save", "config/teams"] {
            assert!(root.join(directory).is_dir());
        }
        assert_eq!(std::fs::read(root.join("content/version")).unwrap(), b"0.8.0\n");
    }

    #[test]
    fn parent_error_return_keeps_display_but_retires_mounts() {
        if isolate(
            "mainloop::launch_probe::tests::parent_error_return_keeps_display_but_retires_mounts",
            false,
        ) {
            return;
        }
        let (status, scope, _application) = launch();
        assert_eq!(status, 1);
        let events = scope.events();
        assert_eq!(
            events,
            [
                Event::ThreadAcquired,
                Event::DirectoriesPrepared,
                Event::DisplayAcquired,
                Event::MountOwnersRetired,
            ]
        );
        assert!(present::has_display());
        scope.assert_mounts_retired();
        assert_directories_survive();
        eprintln!("U02 parent status={status}, events={events:?}, display_live=true, mounts_retired=true, directories_survive=true");
    }

    #[test]
    #[ignore = "U02 intended acquired-prefix unwind; parent characterization must run first"]
    fn failed_launch_retires_only_acquired_services() {
        if isolate(
            "mainloop::launch_probe::tests::failed_launch_retires_only_acquired_services",
            true,
        ) {
            return;
        }
        let (status, scope, _application) = launch();
        assert_eq!(status, 1);
        assert_eq!(
            scope.events(),
            [
                Event::ThreadAcquired,
                Event::DirectoriesPrepared,
                Event::DisplayAcquired,
                Event::TeardownStarted,
                Event::GraphicsUninitReturned,
                Event::DispatchClearReturned,
                Event::MountOwnersRetired,
                Event::ThreadRetirementReturned,
            ]
        );
        assert!(!present::has_display());
        scope.assert_mounts_retired();
        assert_directories_survive();
    }
}
