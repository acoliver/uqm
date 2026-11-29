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
    InputAcquired,
    AudioAcquired,
    KernelAcquired,
    PreparedAdmitted,
    AudioAcquireStarted,
    KernelAdmissionStarted,
    KernelRetired,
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
    fail_at: Event,
    panic_at_checkpoint: bool,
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
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.0.rename(from, to)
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
}

pub(crate) fn checkpoint(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    event: Event,
) -> bool {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(probe) = active.as_mut() else {
            return false;
        };
        if event == Event::DisplayAcquired {
            assert!(renderer.has_display());
            assert!(probe.mount_disk.as_ref().unwrap().upgrade().is_some());
        }
        probe.events.push((event, thread::current().id()));
        if probe.fail_at == event {
            let fail = std::mem::take(&mut probe.fail_once);
            assert!(
                !(fail && probe.panic_at_checkpoint),
                "injected launch panic at {event:?}"
            );
            fail
        } else {
            false
        }
    })
}

pub(crate) fn stop_after_kernel() -> bool {
    ACTIVE.with(|active| {
        active
            .borrow()
            .as_ref()
            .is_some_and(|probe| !probe.fail_once)
    })
}

struct Scope;

impl Scope {
    fn arm() -> Self {
        Self::at(Event::DisplayAcquired, true)
    }

    fn at(fail_at: Event, fail_once: bool) -> Self {
        ACTIVE.with(|active| {
            let mut active = active.borrow_mut();
            assert!(active.is_none(), "launch probe already armed");
            *active = Some(Probe {
                fail_once,
                panic_at_checkpoint: false,
                fail_at,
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
            assert!(!probe.fail_once, "failure checkpoint was not reached");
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
    use uqm_engine::Game;

    const CHILD: &str = "UQM_U02_LAUNCH_PROBE_CHILD";

    fn isolate(test: &str, ignored: bool) -> bool {
        if std::env::var(CHILD).as_deref() == Ok(test) {
            return false;
        }
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp");
        std::fs::create_dir_all(&directory).unwrap();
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

    fn content_fixture(root: &Path, with_assets: bool) -> std::path::PathBuf {
        let content = root.join("content");
        std::fs::create_dir(&content).unwrap();
        if with_assets {
            let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../sc2/content/packages/uqm-0.8.0-content.uqm");
            zip::ZipArchive::new(std::fs::File::open(archive).unwrap())
                .unwrap()
                .extract(&content)
                .unwrap();
        }
        std::fs::write(content.join("version"), b"0.8.0\n").unwrap();
        content
    }

    fn launch() -> (i32, Scope, Application) {
        uqm_platform::install(false);
        let root = std::env::current_dir().unwrap();
        let content = content_fixture(&root, false);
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
        assert!(!application.game.kernel.renderer.has_display());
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
        assert_eq!(
            std::fs::read(root.join("content/version")).unwrap(),
            b"0.8.0\n"
        );
    }

    #[test]
    fn failed_launch_retires_only_acquired_services() {
        if isolate(
            "mainloop::launch_probe::tests::failed_launch_retires_only_acquired_services",
            false,
        ) {
            return;
        }
        let (status, scope, application) = launch();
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
        assert!(!application.game.kernel.renderer.has_display());
        scope.assert_mounts_retired();
        assert_directories_survive();
    }
    #[test]
    fn every_acquired_prefix_retires_and_the_same_application_retries() {
        let test = "mainloop::launch_probe::tests::every_acquired_prefix_retires_and_the_same_application_retries";
        if isolate(test, false) {
            return;
        }
        uqm_platform::install(false);
        let root = std::env::current_dir().unwrap();
        let content = content_fixture(&root, true);
        let options = ParsedOptions {
            config_dir: Some(root.join("config").to_str().unwrap().into()),
            content_dir: Some(content.to_str().unwrap().into()),
            resolution_width: 320,
            resolution_height: 240,
            scaler: 0,
            sound_driver: 2,
            ..Default::default()
        };
        let mut application = Application::new(Game::new(), None);
        application.install_input(uqm_engine::input::InputControls::default());
        let acquisitions = [
            Event::DirectoriesPrepared,
            Event::DisplayAcquired,
            Event::InputAcquired,
            Event::AudioAcquired,
            Event::KernelAcquired,
        ];
        for (index, stage) in acquisitions.into_iter().enumerate() {
            let scope = Scope::at(stage, true);
            assert_eq!(
                run(&mut application, &["uqm".into()], &options),
                1,
                "{stage:?}"
            );
            let events = scope.events();
            let release = &events[events
                .iter()
                .position(|event| *event == Event::TeardownStarted)
                .unwrap()..];
            let mut expected = vec![Event::TeardownStarted];
            if index >= 4 {
                expected.push(Event::KernelRetired);
            }
            if index >= 3 {
                expected.push(Event::AudioUninitReturned);
            }
            if index >= 2 {
                expected.push(Event::InputUninitReturned);
            }
            if index >= 1 {
                expected.push(Event::GraphicsUninitReturned);
            }
            expected.extend([
                Event::DispatchClearReturned,
                Event::MountOwnersRetired,
                Event::ThreadRetirementReturned,
            ]);
            assert_eq!(release, expected, "{stage:?}");
            assert!(!application.game.kernel.renderer.has_display());
            assert!(application.game.kernel.admitted_content().is_none());
            scope.assert_mounts_retired();
            assert_directories_survive();
            drop(scope);
            let retry = Scope::at(stage, false);
            assert_eq!(
                run(&mut application, &["uqm".into()], &options),
                0,
                "retry after {stage:?}"
            );
            assert!(retry.events().contains(&Event::KernelAcquired));
            assert!(!application.game.kernel.renderer.has_display());
            retry.assert_mounts_retired();
            assert_directories_survive();
        }
    }
    #[test]
    fn panic_during_admission_retires_services_before_the_application_is_dropped() {
        let name = "mainloop::launch_probe::tests::panic_during_admission_retires_services_before_the_application_is_dropped";
        if isolate(name, false) {
            return;
        }
        uqm_platform::install(false);
        let root = std::env::current_dir().unwrap();
        let content = content_fixture(&root, true);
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
        let scope = Scope::at(Event::KernelAcquired, true);
        ACTIVE.with(|active| active.borrow_mut().as_mut().unwrap().panic_at_checkpoint = true);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(&mut application, &["uqm".into()], &options)
        }));
        assert!(result.is_err());
        let events = scope.events();
        let kernel = events
            .iter()
            .position(|event| *event == Event::KernelAcquired)
            .unwrap();
        assert_eq!(
            &events[kernel..],
            &[
                Event::KernelAcquired,
                Event::TeardownStarted,
                Event::KernelRetired,
                Event::AudioUninitReturned,
                Event::InputUninitReturned,
                Event::GraphicsUninitReturned,
                Event::DispatchClearReturned,
                Event::MountOwnersRetired,
                Event::ThreadRetirementReturned,
            ]
        );
        assert!(!application.game.kernel.renderer.has_display());
        assert!(application.game.kernel.admitted_content().is_none());
        scope.assert_mounts_retired();
        assert_directories_survive();
    }
}
