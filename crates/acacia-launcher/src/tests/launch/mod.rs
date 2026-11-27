use std::time::Duration;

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

    assert!(matches!(error, LauncherError::EditorNotFound(_)));
    assert!(
        error
            .to_string()
            .contains(&bundle.tool(Tool::Editor).display().to_string()),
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
    let project = temp.path().join("project");
    fs::create_dir_all(&project).unwrap();

    let plan = launch_plan_with_editor(&store, project.clone(), editor.clone()).unwrap();

    assert_eq!(plan.executable, editor);
    assert_eq!(plan.project_path, project);
    assert!(plan.log_path.starts_with(store.logs_dir()));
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
            engine_paths: None,
        },
    )
    .unwrap();

    let err = launch_plan_with_editor(&store, project, editor).unwrap_err();

    assert!(matches!(err, LauncherError::UnsupportedEditorPackages { .. }));
    assert!(err.to_string().contains("acacia-rendering3d"));
}

/// A process that outlives the watch, so the verdict has to come from the
/// snapshot rather than from the child having exited.
fn running_editor_stub() -> Child {
    Command::new("sleep").arg("30").spawn().unwrap()
}

/// A startup directory holding the snapshot of `events`, and the report that
/// wrote it, which stands in for the editor while it lives.
fn reported(dir: &Path, events: &[StartupEvent]) -> (StartupFiles, StartupReport) {
    let files = StartupFiles::in_dir(dir.join("startup"));
    let report = StartupReport::to_dir(files.clone(), 1).unwrap();
    for event in events {
        report.record(event.clone());
    }
    (files, report)
}

fn boot() -> StartupEvent {
    StartupEvent::Step {
        step: StartupStep::Boot,
        detail: "Metal".into(),
    }
}

#[test]
fn editor_startup_reports_ready_when_the_editor_says_the_project_opened() {
    let temp = tempfile::tempdir().unwrap();
    let (files, _editor) = reported(temp.path(), &[boot(), StartupEvent::Ready]);
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&files, &mut child, Duration::from_millis(500));

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(startup, EditorStartup::Ready);
}

#[test]
fn editor_startup_reports_the_reason_the_startup_world_failed() {
    let temp = tempfile::tempdir().unwrap();
    let (files, _editor) = reported(
        temp.path(),
        &[
            boot(),
            StartupEvent::Failed {
                reason: "could not open editor project at /gone".into(),
            },
        ],
    );
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&files, &mut child, Duration::from_millis(500));

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(
        startup,
        EditorStartup::Failed("could not open editor project at /gone".to_string())
    );
}

#[test]
fn editor_startup_times_out_distinguishably_when_the_editor_never_answers() {
    let temp = tempfile::tempdir().unwrap();
    let (files, _editor) = reported(temp.path(), &[boot()]);
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&files, &mut child, Duration::from_millis(200));

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(startup, EditorStartup::TimedOut);
}

#[test]
fn editor_startup_fails_rather_than_waiting_out_an_editor_that_died() {
    let temp = tempfile::tempdir().unwrap();
    let (files, _editor) = reported(temp.path(), &[boot()]);
    let mut child = Command::new("true").spawn().unwrap();

    let startup = wait_for_editor_startup(&files, &mut child, Duration::from_secs(30));

    let EditorStartup::Failed(reason) = startup else {
        panic!("a dead editor must be a failure, not a timeout");
    };
    assert!(reason.contains("without opening the project"), "{reason}");
}

#[test]
fn editor_startup_ignores_the_verdict_a_previous_launch_left_behind() {
    let temp = tempfile::tempdir().unwrap();
    let (files, earlier) = reported(
        temp.path(),
        &[StartupEvent::Failed {
            reason: "stale run".into(),
        }],
    );
    drop(earlier);
    let mut child = running_editor_stub();

    remove_snapshot(&files).unwrap();
    let startup = wait_for_editor_startup(&files, &mut child, Duration::from_millis(200));

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(startup, EditorStartup::TimedOut);
}

#[test]
fn editor_startup_fails_on_a_snapshot_it_cannot_read() {
    let temp = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(temp.path().join("startup"));
    fs::create_dir_all(files.dir()).unwrap();
    fs::write(files.current(), "ACACIA_EDITOR_READY ok\n").unwrap();
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&files, &mut child, Duration::from_millis(500));

    let _ = child.kill();
    let _ = child.wait();
    let EditorStartup::Failed(reason) = startup else {
        panic!("an unreadable snapshot must fail the open, got {startup:?}");
    };
    assert!(reason.contains("cannot read"), "{reason}");
}
