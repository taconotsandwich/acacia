use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::startup::report::StartupReport;
use acacia_editor_protocol::startup::{StartupEvent, StartupStep};
use acacia_paths::install::{Bundle, INSTALL_IDENTITY_FILE, Tool};
use acacia_project::scaffold::PackageScaffoldOptions;

use super::*;
use crate::test_support::{packages, write_editor_manifest};

fn installed(bundle: Bundle) -> Bundle {
    let resources = bundle.resources_dir();
    fs::create_dir_all(&resources).unwrap();
    fs::write(resources.join(INSTALL_IDENTITY_FILE), b"{}").unwrap();
    bundle
}

fn write_empty(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"").unwrap();
}

#[test]
fn bundled_launchers_resolve_the_editor_their_bundle_ships() {
    let temp = tempfile::tempdir().unwrap();
    for bundle in [
        installed(Bundle::macos(temp.path().join("acacia.app/Contents"))),
        installed(Bundle::macos(temp.path().join("payload/Contents"))),
        installed(Bundle::prefix(temp.path().join("acacia-ubuntu"))),
    ] {
        write_empty(&bundle.tool(Tool::Launcher));
        write_empty(&bundle.tool(Tool::Editor));

        assert_eq!(
            resolve_editor_executable_for(&bundle.tool(Tool::Launcher)).unwrap(),
            bundle.tool(Tool::Editor)
        );
    }
}

#[test]
fn resolve_editor_executable_falls_back_to_sibling_binary() {
    let temp = tempfile::tempdir().unwrap();
    let bin_dir = temp.path().join("target/release");
    let launcher = bin_dir.join(Tool::Launcher.file_name());
    let editor = bin_dir.join(Tool::Editor.file_name());
    write_empty(&launcher);
    write_empty(&editor);

    assert_eq!(resolve_editor_executable_for(&launcher).unwrap(), editor);
}

#[test]
fn a_bundle_without_its_editor_names_where_it_looked() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::macos(temp.path().join("acacia.app/Contents")));
    write_empty(&bundle.tool(Tool::Launcher));

    let error = resolve_editor_executable_for(&bundle.tool(Tool::Launcher)).unwrap_err();

    let expected = bundle.tool(Tool::Editor).display().to_string();
    assert!(
        matches!(&error, LauncherError::EditorNotFound(path) if path == &expected),
        "{error}"
    );
}

#[test]
fn editor_package_manifest_uses_outer_contents_for_helper_app() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::macos(temp.path().join("Acacia.app/Contents")));
    let editor = temp
        .path()
        .join("Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-app");
    let expected = write_editor_manifest(&bundle.resources_dir(), "test", &[]);
    write_empty(&editor);

    assert_eq!(
        load_editor_package_manifest_for_executable(&editor).unwrap().unwrap(),
        expected
    );
}

#[test]
fn a_cargo_built_editor_has_no_package_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let bin_dir = temp.path().join("target/release");
    let editor = bin_dir.join(Tool::Editor.file_name());
    write_empty(&editor);
    write_editor_manifest(&bin_dir, "core", &[]);

    assert_eq!(load_editor_package_manifest_for_executable(&editor).unwrap(), None);
}

#[test]
fn launch_plan_uses_resolved_editor_and_log_dir() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let editor = temp.path().join("target/release/acacia-editor-app");
    let project = temp.path().join("my_project-name");
    fs::create_dir_all(&project).unwrap();

    let plan = launch_plan_with_editor(&store, project.clone(), editor.clone()).unwrap();

    assert_eq!(plan.executable, editor);
    assert_eq!(plan.project_path, project);
    assert_eq!(plan.log_path.parent(), Some(store.logs_dir().as_path()));
    assert!(
        plan.log_path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .contains("my_project-name"),
        "{}",
        plan.log_path.display()
    );
}

#[test]
fn the_editor_reports_its_startup_into_the_projects_startup_directory() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let project = temp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let files = store.startup_files(&project);
    let plan = launch_plan_with_editor(&store, project, temp.path().join("editor")).unwrap();

    let command = editor_command(&plan, GraphicsBackendPreference::Native, &files);

    let dir = command
        .get_envs()
        .find(|(key, _)| *key == std::ffi::OsStr::new(STARTUP_DIR_ENV))
        .and_then(|(_, value)| value);
    assert_eq!(dir, Some(files.dir().as_os_str()));
}

#[test]
fn the_editor_starts_on_the_chosen_graphics_backend() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let project = temp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let plan = launch_plan_with_editor(&store, project.clone(), temp.path().join("editor")).unwrap();

    for (backend, value) in [
        (GraphicsBackendPreference::Native, "native"),
        (GraphicsBackendPreference::Wgpu, "wgpu"),
    ] {
        let command = editor_command(&plan, backend, &store.startup_files(&project));
        let envs = command
            .get_envs()
            .map(|(key, value)| (key.to_owned(), value.map(ToOwned::to_owned)))
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(
            envs.get(std::ffi::OsStr::new("ACACIA_GRAPHICS_BACKEND")),
            Some(&Some(value.into()))
        );
        assert_eq!(
            envs.get(std::ffi::OsStr::new("ACACIA_EDITOR_PROJECT")),
            Some(&Some(project.clone().into_os_string()))
        );
    }
}

#[test]
fn launch_plan_rejects_project_unsupported_by_editor_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let bundle = installed(Bundle::prefix(temp.path().join("acacia-ubuntu")));
    let editor = bundle.tool(Tool::Editor);
    let project = temp.path().join("project");
    write_empty(&editor);
    write_editor_manifest(&bundle.resources_dir(), "core", &[]);
    acacia_project::scaffold::create_project_with_packages(
        &project,
        "project",
        PackageScaffoldOptions {
            force: false,
            engine_packages: packages(&["acacia-rendering3d"]),
            skip_git_init: true,
        },
    )
    .unwrap();

    let err = launch_plan_with_editor(&store, project, editor).unwrap_err();

    assert!(
        matches!(
            &err,
            LauncherError::UnsupportedEditorPackages { mode, missing }
                if mode == "core" && missing.contains("acacia-rendering3d")
        ),
        "{err}"
    );
}

/// A project, the store and settings to open it with, and a plan that starts
/// `editor` on it.
fn planned(temp: &Path, editor: PathBuf) -> (LauncherStore, LauncherConfig, EditorLaunchPlan) {
    let store = LauncherStore::at(temp.join("state"));
    let config = store.load_config().unwrap().config;
    let project = temp.join("project");
    fs::create_dir_all(&project).unwrap();
    let plan = launch_plan_with_editor(&store, project, editor).unwrap();
    (store, config, plan)
}

#[cfg(unix)]
fn fake_editor(dir: &Path, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let path = dir.join(Tool::Editor.file_name());
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn a_launch_starts_the_editor_on_a_fresh_snapshot_and_adds_to_its_log() {
    let temp = tempfile::tempdir().unwrap();
    let editor = fake_editor(
        temp.path(),
        "echo \"reports to $ACACIA_EDITOR_STARTUP_DIR\"\necho \"on $ACACIA_GRAPHICS_BACKEND\" >&2",
    );
    let (store, mut config, plan) = planned(temp.path(), editor);
    config.graphics_backend = GraphicsBackendPreference::Wgpu;
    store.save_config(&config).unwrap();
    let files = store.startup_files(&plan.project_path);
    // An earlier start left its snapshot and its log behind.
    fs::create_dir_all(files.dir()).unwrap();
    fs::write(files.current(), "{}").unwrap();
    fs::write(&plan.log_path, "an earlier launch\n").unwrap();

    let Launch::Started(mut launch) = start_editor(&store, &mut config, plan.clone()).unwrap() else {
        panic!("no editor had the project open");
    };
    assert!(launch.child.wait().unwrap().success());

    assert!(!files.current().exists(), "the earlier snapshot is gone");
    assert_eq!(launch.files, files);
    assert_eq!(launch.log_path, plan.log_path);
    assert_eq!(launch.log_start, "an earlier launch\n".len() as u64);
    assert_eq!(
        fs::read_to_string(&plan.log_path).unwrap(),
        format!("an earlier launch\nreports to {}\non wgpu\n", files.dir().display())
    );
    assert_eq!(
        config.active_sessions,
        [EditorSession {
            project_path: plan.project_path.clone(),
            pid: launch.child.id(),
        }]
    );
    let saved = store.load_config().unwrap().config;
    assert_eq!(saved.recent_projects[0].path, plan.project_path);
}

/// The test holding the lock stands in for an editor that has the project
/// open, since a lock is per open file.
#[test]
fn a_project_an_editor_holds_is_not_started_again() {
    let temp = tempfile::tempdir().unwrap();
    let (store, mut config, plan) = planned(temp.path(), temp.path().join("never-run"));
    let files = store.startup_files(&plan.project_path);
    let report = StartupReport::to_dir(files.clone(), 7).unwrap();
    report.record(StartupEvent::Step {
        step: StartupStep::Boot,
        detail: String::new(),
    });

    for mode in [HostMode::Live, HostMode::Headless] {
        let _editor = EditorLock::acquire(&plan.project_path, mode).unwrap();
        let launch = start_editor(&store, &mut config, plan.clone()).unwrap();
        assert!(matches!(launch, Launch::AlreadyOpen), "{mode:?}");
    }
    assert_eq!(
        files.read_current().unwrap().map(|snapshot| snapshot.pid),
        Some(7),
        "the open editor's snapshot is left alone"
    );
    assert!(config.active_sessions.is_empty());
}

#[test]
fn a_launch_that_cannot_start_the_editor_says_what_failed_and_records_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing-editor");
    let (store, mut config, plan) = planned(temp.path(), missing.clone());

    let Err(spawn) = start_editor(&store, &mut config, plan.clone()) else {
        panic!("there is no editor to start");
    };
    assert!(
        matches!(&spawn, LauncherError::EditorSpawn { path, .. } if *path == missing.display().to_string()),
        "{spawn}"
    );

    fs::remove_file(&plan.log_path).unwrap();
    fs::create_dir_all(&plan.log_path).unwrap();
    let Err(log) = start_editor(&store, &mut config, plan.clone()) else {
        panic!("the log is a directory");
    };
    assert!(matches!(log, LauncherError::LaunchLog { .. }), "{log}");

    let files = store.startup_files(&plan.project_path);
    fs::create_dir_all(files.current().join("in-the-way")).unwrap();
    let Err(dir) = start_editor(&store, &mut config, plan) else {
        panic!("the snapshot cannot be removed");
    };
    assert!(matches!(dir, LauncherError::StartupDir { .. }), "{dir}");

    assert!(config.active_sessions.is_empty());
    assert!(config.recent_projects.is_empty());
}
