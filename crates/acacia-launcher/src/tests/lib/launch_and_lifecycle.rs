use std::time::Duration;

use super::*;
use crate::launch::{
    bundled_editor_dotnet_dir, launch_plan_with_editor,
    load_editor_package_manifest_for_executable, resolve_editor_executable_from_launch_paths,
    resolve_editor_executable_from_launcher_path, wait_for_editor_startup,
    MACOS_EDITOR_HELPER_EXECUTABLE_RELATIVE_PATH,
};

#[test]
fn resolve_editor_executable_prefers_same_bundle_editor_binary() {
    // In the unified `.app` the launcher binary itself is the bundle entry
    // (`Contents/MacOS/acacia`, the CFBundleExecutable), so the editor shell
    // resolves as its immediate sibling.
    let temp = tempfile::tempdir().unwrap();
    let macos_dir = temp.path().join("target/dev-app/acacia.app/Contents/MacOS");
    let launcher = macos_dir.join("acacia");
    let editor = macos_dir.join("acacia-editor-app");
    fs::create_dir_all(&macos_dir).unwrap();
    fs::write(&launcher, b"").unwrap();
    fs::write(&editor, b"").unwrap();

    let resolved = resolve_editor_executable_from_launcher_path(&launcher).unwrap();

    assert_eq!(resolved, editor);
}

#[test]
fn resolve_editor_executable_uses_app_bundle_when_current_exe_follows_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let app_dir = temp.path().join("acacia.app");
    let editor = app_dir.join("Contents/MacOS/acacia-editor-app");
    fs::create_dir_all(editor.parent().unwrap()).unwrap();
    fs::write(&editor, b"").unwrap();

    let canonical_dir = temp.path().join("target/debug");
    let canonical_launcher = canonical_dir.join("acacia-launcher-app");
    let canonical_editor = canonical_dir.join("acacia-editor-app");
    fs::create_dir_all(&canonical_dir).unwrap();
    fs::write(&canonical_launcher, b"").unwrap();
    fs::write(&canonical_editor, b"").unwrap();

    assert_eq!(
        resolve_editor_executable_from_launch_paths(
            Some(&canonical_launcher),
            Some(&app_dir),
            &canonical_launcher,
        )
        .unwrap(),
        editor
    );
}

#[test]
fn resolve_editor_executable_prefers_nested_helper_app() {
    let temp = tempfile::tempdir().unwrap();
    let app_dir = temp.path().join("acacia.app");
    let macos_dir = app_dir.join("Contents/MacOS");
    let launcher = macos_dir.join("acacia");
    let sibling_editor = macos_dir.join("acacia-editor-app");
    let helper_editor = app_dir.join(MACOS_EDITOR_HELPER_EXECUTABLE_RELATIVE_PATH);
    fs::create_dir_all(helper_editor.parent().unwrap()).unwrap();
    fs::create_dir_all(&macos_dir).unwrap();
    fs::write(&launcher, b"").unwrap();
    fs::write(&sibling_editor, b"").unwrap();
    fs::write(&helper_editor, b"").unwrap();

    assert_eq!(
        resolve_editor_executable_from_launch_paths(None, Some(&app_dir), &launcher).unwrap(),
        helper_editor
    );
    assert_eq!(
        resolve_editor_executable_from_launcher_path(&launcher).unwrap(),
        helper_editor
    );
}

#[test]
fn resolve_editor_executable_falls_back_to_sibling_binary() {
    let temp = tempfile::tempdir().unwrap();
    let bin_dir = temp.path().join("target/release");
    let launcher = bin_dir.join("acacia-launcher-app");
    let editor = bin_dir.join("acacia-editor-app");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(&launcher, b"").unwrap();
    fs::write(&editor, b"").unwrap();

    let resolved = resolve_editor_executable_from_launcher_path(&launcher).unwrap();

    assert_eq!(resolved, editor);
}

#[test]
fn bundled_editor_dotnet_dir_tracks_macos_and_linux_layouts() {
    let temp = tempfile::tempdir().unwrap();
    let macos_editor = temp
        .path()
        .join("Acacia.app/Contents/MacOS/acacia-editor-app");
    let macos_dotnet = temp.path().join("Acacia.app/Contents/lib/dotnet");
    fs::create_dir_all(macos_editor.parent().unwrap()).unwrap();
    fs::create_dir_all(&macos_dotnet).unwrap();
    fs::write(macos_dotnet.join("Acacia.Editor.dll"), b"").unwrap();
    fs::write(macos_dotnet.join("Acacia.Editor.runtimeconfig.json"), b"{}").unwrap();

    assert_eq!(bundled_editor_dotnet_dir(&macos_editor), Some(macos_dotnet));

    let linux_editor = temp.path().join("acacia-ubuntu/bin/acacia-editor-app");
    let linux_dotnet = temp.path().join("acacia-ubuntu/lib/dotnet");
    fs::create_dir_all(linux_editor.parent().unwrap()).unwrap();
    fs::create_dir_all(&linux_dotnet).unwrap();
    fs::write(linux_dotnet.join("Acacia.Editor.dll"), b"").unwrap();
    fs::write(linux_dotnet.join("Acacia.Editor.runtimeconfig.json"), b"{}").unwrap();

    assert_eq!(bundled_editor_dotnet_dir(&linux_editor), Some(linux_dotnet));
    assert_eq!(
        bundled_editor_dotnet_dir(&temp.path().join("target/debug/acacia-editor-app")),
        None
    );
}

#[test]
fn bundled_editor_dotnet_dir_uses_outer_contents_for_helper_app() {
    let temp = tempfile::tempdir().unwrap();
    let outer_app = temp.path().join("Acacia.app");
    let editor = outer_app
        .join("Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-app");
    let outer_dotnet = outer_app.join("Contents/lib/dotnet");
    fs::create_dir_all(editor.parent().unwrap()).unwrap();
    fs::write(&editor, b"").unwrap();

    assert!(!outer_dotnet.exists());
    assert_eq!(bundled_editor_dotnet_dir(&editor), Some(outer_dotnet));
}

#[test]
fn editor_package_manifest_uses_outer_contents_for_helper_app() {
    let temp = tempfile::tempdir().unwrap();
    let outer_app = temp.path().join("Acacia.app");
    let editor = outer_app
        .join("Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-app");
    let expected = write_editor_manifest(&outer_app.join("Contents/Resources"), "test", &[]);
    fs::create_dir_all(editor.parent().unwrap()).unwrap();
    fs::write(&editor, b"").unwrap();

    assert_eq!(
        load_editor_package_manifest_for_executable(&editor)
            .unwrap()
            .unwrap(),
        expected
    );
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
fn launch_plan_rejects_project_unsupported_by_editor_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let bin_dir = temp.path().join("target/release");
    let editor = bin_dir.join("acacia-editor-app");
    let project = temp.path().join("project");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(&editor, b"").unwrap();
    write_editor_manifest(&bin_dir, "core", &[]);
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

    assert!(matches!(
        err,
        LauncherError::UnsupportedEditorPackages { .. }
    ));
    assert!(err.to_string().contains("acacia-rendering3d"));
}

#[test]
fn delete_project_uses_trash_and_removes_records() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let info = create_project_with_git(
        &store,
        &mut config,
        "delete-me",
        &profile_packages("3d"),
        true,
    )
    .unwrap();
    let trash = MockTrash::new();

    delete_project(&store, &mut config, &info.path, &trash).unwrap();

    assert_eq!(trash.paths.borrow().as_slice(), &[info.path]);
    assert!(config.known_projects.is_empty());
    assert!(config.recent_projects.is_empty());
}

#[test]
fn unregister_project_removes_records_without_trashing() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let info = create_project_with_git(
        &store,
        &mut config,
        "unregister-me",
        &profile_packages("3d"),
        true,
    )
    .unwrap();

    unregister_project(&store, &mut config, &info.path).unwrap();

    assert!(info.path.exists(), "unregister must not touch the folder");
    assert!(config.known_projects.is_empty());
    assert!(config.recent_projects.is_empty());
}

#[test]
fn unregister_project_rejects_a_project_with_a_running_session() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let info =
        create_project_with_git(&store, &mut config, "in-use", &profile_packages("3d"), true)
            .unwrap();
    config.active_sessions.push(EditorSession {
        project_path: info.path.clone(),
        pid: std::process::id(),
    });

    let err = unregister_project(&store, &mut config, &info.path).unwrap_err();

    assert!(matches!(err, LauncherError::ProjectInUse { .. }));
}

#[test]
fn active_session_pid_reports_a_running_session_and_prunes_stale_ones() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    let running = temp.path().join("running-project");
    let stale = temp.path().join("stale-project");
    // A pid that used to be real but has already exited, so
    // `process_is_running` reports it as gone without relying on any
    // particular pid_max/reuse assumption of the test host.
    let mut dead = Command::new("true").spawn().unwrap();
    let dead_pid = dead.id();
    dead.wait().unwrap();
    config.active_sessions.push(EditorSession {
        project_path: running.clone(),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: stale.clone(),
        pid: dead_pid,
    });

    assert_eq!(
        active_session_pid(&mut config, &running),
        Some(std::process::id())
    );
    assert_eq!(active_session_pid(&mut config, &stale), None);
    assert_eq!(config.active_sessions.len(), 1);
}

/// A pid that used to be real but has already exited.
fn exited_pid() -> u32 {
    let mut exited = Command::new("true").spawn().unwrap();
    let pid = exited.id();
    exited.wait().unwrap();
    pid
}

#[test]
fn load_config_prunes_and_persists_sessions_whose_editor_exited() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running-project"),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("stale-project"),
        pid: exited_pid(),
    });
    store.save_config(&config).unwrap();

    let reloaded = store.load_config().unwrap();

    assert_eq!(reloaded.active_sessions.len(), 1);
    assert_eq!(reloaded.active_sessions[0].pid, std::process::id());
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("running-project"), "{state}");
    assert!(!state.contains("stale-project"), "{state}");
}

#[test]
fn refresh_prunes_and_persists_sessions_whose_editor_exited() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.project_root = temp.path().join("projects");
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running-project"),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("stale-project"),
        pid: exited_pid(),
    });
    let mut controller = crate::presentation::LauncherController::new(store.clone(), config, None);

    controller.refresh();

    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("running-project"), "{state}");
    assert!(!state.contains("stale-project"), "{state}");
}

#[test]
#[ignore = "moves a temporary directory to the operating system Trash"]
fn system_trash_moves_directory_to_os_trash() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("trash-check");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("marker.txt"), "trash").unwrap();

    SystemTrash.move_to_trash(&project).unwrap();

    assert!(!project.exists());
}

/// A process that outlives the watch, so the verdict has to come from the log
/// rather than from the child having exited.
fn running_editor_stub() -> Child {
    Command::new("sleep").arg("30").spawn().unwrap()
}

fn write_editor_log(dir: &Path, lines: &str) -> PathBuf {
    let log_path = dir.join("editor.log");
    fs::write(&log_path, lines).unwrap();
    log_path
}

#[test]
fn editor_startup_reports_ready_when_the_editor_says_the_project_opened() {
    let temp = tempfile::tempdir().unwrap();
    let log_path = write_editor_log(
        temp.path(),
        "warming up\nACACIA_EDITOR_READY ok\nrendering\n",
    );
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&log_path, 0, &mut child, Duration::from_millis(500));

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(startup, EditorStartup::Ready);
}

#[test]
fn editor_startup_reports_the_reason_the_startup_world_failed() {
    let temp = tempfile::tempdir().unwrap();
    let log_path = write_editor_log(
        temp.path(),
        "warming up\nACACIA_EDITOR_READY failed could not open editor project at /gone\n",
    );
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&log_path, 0, &mut child, Duration::from_millis(500));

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
    let log_path = write_editor_log(temp.path(), "warming up\n");
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(&log_path, 0, &mut child, Duration::from_millis(200));

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(startup, EditorStartup::TimedOut);
}

#[test]
fn editor_startup_fails_rather_than_waiting_out_an_editor_that_died() {
    let temp = tempfile::tempdir().unwrap();
    let log_path = write_editor_log(temp.path(), "warming up\n");
    let mut child = Command::new("true").spawn().unwrap();

    let startup = wait_for_editor_startup(&log_path, 0, &mut child, Duration::from_secs(30));

    let EditorStartup::Failed(reason) = startup else {
        panic!("a dead editor must be a failure, not a timeout");
    };
    assert!(reason.contains("without opening the project"), "{reason}");
}

#[test]
fn editor_startup_ignores_the_verdict_a_previous_launch_left_in_the_log() {
    let temp = tempfile::tempdir().unwrap();
    let stale = "ACACIA_EDITOR_READY failed stale run\n";
    let log_path = write_editor_log(temp.path(), stale);
    let mut child = running_editor_stub();

    let startup = wait_for_editor_startup(
        &log_path,
        stale.len() as u64,
        &mut child,
        Duration::from_millis(200),
    );

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(startup, EditorStartup::TimedOut);
}
