//! Fixtures the launcher's module tests share.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use acacia_editor_protocol::editor_lock::{EditorEndpoint, EditorPresence, HostMode};
#[cfg(unix)]
use acacia_editor_protocol::startup::report::StartupReport;
#[cfg(unix)]
use acacia_editor_protocol::startup::{STARTUP_DIR_ENV, StartupEvent, StartupFiles, StartupStep};
use acacia_engine_packages::{EditorPackageBuildManifest, EnginePackageDomain, resolve_engine_packages};
#[cfg(unix)]
use acacia_paths::install::Tool;

use crate::LauncherError;
use crate::config::LauncherConfig;
use crate::presentation::LauncherController;
use crate::store::{LauncherStore, Trash};

/// A store in `root` whose project and package roots are beside it there, so
/// a test never reads the projects or packages of the user running it.
pub(crate) fn store_in(root: &Path) -> LauncherStore {
    let store = LauncherStore::at(root.join("state"));
    let config = LauncherConfig {
        project_root: root.join("projects"),
        package_root: root.join("packages"),
        ..LauncherConfig::default()
    };
    store.save_config(&config).unwrap();
    store
}

/// A controller that keeps its files and its projects in `root`.
pub(crate) fn controller(root: &Path) -> LauncherController {
    LauncherController::new(
        LauncherStore::at(root.join("user-data")),
        LauncherConfig {
            project_root: root.join("projects"),
            ..Default::default()
        },
        None,
    )
}

pub(crate) struct MockTrash {
    pub(crate) paths: RefCell<Vec<PathBuf>>,
}

impl MockTrash {
    pub(crate) fn new() -> Self {
        Self {
            paths: RefCell::new(Vec::new()),
        }
    }
}

impl Trash for MockTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
        self.paths.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
}

pub(crate) fn packages(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

pub(crate) fn profile_packages(id: &str) -> Vec<String> {
    let mut packages = acacia_engine_packages::resolve_bundled_editor_build_profile(id)
        .unwrap()
        .profile
        .packages;
    packages.retain(|package| {
        package != "*"
            && acacia_engine_packages::package_spec(package)
                .is_none_or(|spec| spec.domain != EnginePackageDomain::Editor)
    });
    if !packages.is_empty() {
        packages.push(acacia_engine_packages::host_platform_package_id().to_string());
    }
    packages
}

pub(crate) fn write_editor_manifest(dir: &Path, mode: &str, requested: &[&str]) -> EditorPackageBuildManifest {
    fs::create_dir_all(dir).unwrap();
    let packages = resolve_engine_packages(requested.iter().copied()).unwrap();
    let manifest = EditorPackageBuildManifest::new(mode, &packages);
    fs::write(
        dir.join(acacia_engine_packages::EDITOR_BUILD_MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    manifest
}

/// A pid that used to be real but has already exited.
pub(crate) fn exited_pid() -> u32 {
    let mut exited = Command::new("true").spawn().unwrap();
    let pid = exited.id();
    exited.wait().unwrap();
    pid
}

/// Put a shell script in the place of `tool` in `dir`.
///
/// `install` writes the executable: a file this process itself has open for
/// writing while another test starts a process cannot be run.
#[cfg(unix)]
pub(crate) fn fake_tool(dir: &Path, tool: Tool, script: &str) -> PathBuf {
    let path = dir.join(tool.file_name());
    let source = path.with_extension("sh");
    fs::write(&source, format!("#!/bin/sh\n{script}\n")).unwrap();
    let installed = Command::new("install")
        .args(["-m", "755"])
        .args([&source, &path])
        .status()
        .unwrap();
    assert!(installed.success());
    path
}

/// Names the mode of a [`stand_in_editor_process`].
#[cfg(unix)]
const STAND_IN_EDITOR: &str = "ACACIA_LAUNCHER_STAND_IN_EDITOR";

/// The session and socket a headless stand-in answers on.
#[cfg(unix)]
pub(crate) fn stand_in_endpoint() -> EditorEndpoint {
    EditorEndpoint {
        session: "stand-in".into(),
        socket: "/stand-in/editor.sock".into(),
    }
}

/// Put an editor and a CLI that open a project the way the real ones do, with
/// no window and no engine, in `dir`, and answer the program they ship with.
/// They run until the folder of their project is gone.
#[cfg(unix)]
pub(crate) fn stand_in_install(dir: &Path) -> PathBuf {
    let test = std::env::current_exe().unwrap();
    for (tool, mode) in [(Tool::Editor, HostMode::Live), (Tool::Cli, HostMode::Headless)] {
        fake_tool(
            dir,
            tool,
            &format!(
                "{STAND_IN_EDITOR}={} exec '{}' --exact test_support::stand_in_editor_process",
                mode.as_str(),
                test.display()
            ),
        );
    }
    dir.join(Tool::Launcher.file_name())
}

/// The process of a [`stand_in_install`]. It does nothing in a test run.
#[cfg(unix)]
#[test]
fn stand_in_editor_process() {
    let Ok(mode) = std::env::var(STAND_IN_EDITOR) else {
        return;
    };
    let project = PathBuf::from(std::env::var_os("ACACIA_EDITOR_PROJECT").unwrap());
    // Long enough for a launcher to find the editor before it is ready.
    let open = || std::thread::sleep(Duration::from_millis(400));
    let held = if mode == HostMode::Headless.as_str() {
        let presence = EditorPresence::open(&project, HostMode::Headless).unwrap();
        open();
        presence.answer_on(Some(stand_in_endpoint())).unwrap();
        presence
    } else {
        let files = StartupFiles::in_dir(std::env::var_os(STARTUP_DIR_ENV).unwrap());
        let report = StartupReport::to_dir(files, std::process::id()).unwrap();
        report.record(StartupEvent::Step {
            step: StartupStep::Project,
            detail: String::new(),
        });
        let presence = EditorPresence::open(&project, HostMode::Live).unwrap();
        open();
        report.record(StartupEvent::Ready);
        presence
    };
    while project.is_dir() {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(held);
}

/// Wait up to ten seconds until the process `pid` has ended and was collected.
#[cfg(unix)]
pub(crate) fn wait_until_gone(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while crate::sessions::process_is_running(pid) {
        assert!(Instant::now() < deadline, "process {pid} still runs");
        std::thread::sleep(Duration::from_millis(10));
    }
}
