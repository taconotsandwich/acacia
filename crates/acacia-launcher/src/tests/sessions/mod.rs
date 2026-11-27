use std::process::Command;

use super::*;
use crate::config::EditorSession;
use crate::project::{create_project_with_git, set_project_root};
use crate::test_support::{MockTrash, profile_packages};

#[test]
fn delete_project_uses_trash_and_removes_records() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let info = create_project_with_git(&store, &mut config, "delete-me", &profile_packages("3d"), true).unwrap();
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
    let info = create_project_with_git(&store, &mut config, "unregister-me", &profile_packages("3d"), true).unwrap();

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
    let info = create_project_with_git(&store, &mut config, "in-use", &profile_packages("3d"), true).unwrap();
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

    assert_eq!(active_session_pid(&mut config, &running), Some(std::process::id()));
    assert_eq!(active_session_pid(&mut config, &stale), None);
    assert_eq!(config.active_sessions.len(), 1);
}
