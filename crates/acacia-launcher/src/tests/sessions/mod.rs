use acacia_editor_protocol::editor_lock::{EditorLock, EditorRecord, HostMode, lock_path, record_path};

use super::*;
use crate::config::EditorSession;
use crate::project::{NewProject, ProjectStart, create_project, set_project_root};
use crate::test_support::{MockTrash, exited_pid, profile_packages};

fn project(store: &LauncherStore, config: &mut LauncherConfig, root: &Path, name: &str) -> std::path::PathBuf {
    set_project_root(store, config, root.join("projects")).unwrap();
    let new = NewProject {
        skip_git_init: true,
        ..NewProject::at(
            config.project_root.join(name),
            ProjectStart::Packages(profile_packages("3d")),
        )
    };
    create_project(store, config, &new).unwrap().path
}

#[test]
fn delete_project_uses_trash_and_removes_records() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let path = project(&store, &mut config, temp.path(), "delete-me");
    config.excluded_projects.push(path.clone());
    store.save_config(&config).unwrap();
    let trash = MockTrash::new();

    delete_project(&store, &mut config, &path, &trash).unwrap();

    assert_eq!(trash.paths.borrow().as_slice(), &[path]);
    assert!(config.known_projects.is_empty());
    assert!(config.recent_projects.is_empty());
    assert!(config.excluded_projects.is_empty());
}

#[test]
fn unregister_project_removes_records_without_trashing() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let path = project(&store, &mut config, temp.path(), "unregister-me");

    unregister_project(&store, &mut config, &path).unwrap();

    assert!(path.exists(), "unregister must not touch the folder");
    assert!(config.known_projects.is_empty());
    assert!(config.recent_projects.is_empty());
    assert_eq!(config.excluded_projects, vec![path]);
}

#[test]
fn unregister_external_project_does_not_record_exclusion() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let external = temp.path().join("outside/game");
    config.known_projects.push(crate::config::ProjectRecord {
        path: external.clone(),
        last_opened_unix: None,
    });
    store.save_config(&config).unwrap();

    unregister_project(&store, &mut config, &external).unwrap();

    assert!(config.known_projects.is_empty());
    assert!(config.excluded_projects.is_empty());
}

#[test]
fn a_project_with_a_running_session_is_neither_unregistered_nor_trashed() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let path = project(&store, &mut config, temp.path(), "in-use");
    config.active_sessions.push(EditorSession {
        project_path: path.clone(),
        pid: std::process::id(),
    });
    store.save_config(&config).unwrap();
    let trash = MockTrash::new();

    let unregister = unregister_project(&store, &mut config, &path).unwrap_err();
    let delete = delete_project(&store, &mut config, &path, &trash).unwrap_err();

    for error in [unregister, delete] {
        assert!(
            matches!(&error, LauncherError::ProjectInUse { path: named, .. } if *named == path.display().to_string()),
            "{error}"
        );
        assert!(
            error
                .to_string()
                .contains(&format!("process id {}", std::process::id())),
            "{error}"
        );
    }
    assert!(trash.paths.borrow().is_empty());
    assert_eq!(config.known_projects.len(), 1);
}

/// An editor whose session is not on record, such as one no launcher
/// started, still holds the project's lock. The test holding it stands in
/// for that editor, since a lock is per open file.
#[test]
fn a_project_whose_lock_is_held_is_neither_unregistered_nor_trashed() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let path = project(&store, &mut config, temp.path(), "locked");
    let editor = EditorLock::acquire(&path, HostMode::Live).unwrap();
    let trash = MockTrash::new();

    assert!(matches!(
        unregister_project(&store, &mut config, &path),
        Err(LauncherError::ProjectInUse { .. })
    ));
    assert!(matches!(
        delete_project(&store, &mut config, &path, &trash),
        Err(LauncherError::ProjectInUse { .. })
    ));
    drop(editor);
    unregister_project(&store, &mut config, &path).unwrap();
    assert!(config.known_projects.is_empty());
}

#[test]
fn an_editor_runs_while_its_session_runs_or_it_holds_the_lock() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let by_session = temp.path().join("by-session");
    let by_lock = temp.path().join("by-lock");
    std::fs::create_dir(&by_lock).unwrap();
    let stale = temp.path().join("stale");
    config.active_sessions.push(EditorSession {
        project_path: by_session.clone(),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: stale.clone(),
        pid: exited_pid(),
    });
    assert!(editor_running(&config, &by_session).unwrap());
    assert!(!editor_running(&config, &stale).unwrap());
    assert!(!editor_running(&config, &temp.path().join("never-opened")).unwrap());
    for mode in [HostMode::Live, HostMode::Headless] {
        let editor = EditorLock::acquire(&by_lock, mode).unwrap();
        assert!(editor_running(&config, &by_lock).unwrap(), "{mode:?}");
        drop(editor);
        assert!(!editor_running(&config, &by_lock).unwrap(), "{mode:?}");
    }
}

#[test]
fn a_record_beside_a_free_lock_is_no_running_editor() {
    let temp = tempfile::tempdir().unwrap();
    drop(EditorLock::acquire(temp.path(), HostMode::Live).unwrap());
    let record = EditorRecord {
        pid: std::process::id(),
        mode: HostMode::Live,
        endpoint: None,
    };
    std::fs::write(record_path(temp.path()), serde_json::to_vec(&record).unwrap()).unwrap();

    assert!(!editor_running(&LauncherConfig::default(), temp.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn a_lock_that_cannot_be_probed_says_so() {
    let temp = tempfile::tempdir().unwrap();
    let lock = lock_path(temp.path());
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&lock, &lock).unwrap();

    let error = editor_running(&LauncherConfig::default(), temp.path()).unwrap_err();
    assert!(
        matches!(&error, LauncherError::EditorLock { path, .. } if *path == temp.path().display().to_string()),
        "{error}"
    );
}

#[test]
fn cleaning_drops_only_the_sessions_whose_editor_exited() {
    let mut config = LauncherConfig {
        active_sessions: vec![
            EditorSession {
                project_path: "/running".into(),
                pid: std::process::id(),
            },
            EditorSession {
                project_path: "/stale".into(),
                pid: exited_pid(),
            },
        ],
        ..LauncherConfig::default()
    };

    assert!(clean_inactive_sessions(&mut config));
    assert!(!clean_inactive_sessions(&mut config));
    assert_eq!(config.active_sessions.len(), 1);
    assert_eq!(config.active_sessions[0].pid, std::process::id());
}
