use std::path::{Path, PathBuf};

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::startup::StartupEvent;
use acacia_editor_protocol::startup::report::StartupReport;

use super::*;
use crate::config::{EditorSession, LauncherConfig};
use crate::presentation::LauncherController;
use crate::store::LauncherStore;
use crate::test_support::exited_pid;

fn project(name: &str, path: &str, last_opened_unix: Option<u64>) -> ProjectInfo {
    ProjectInfo {
        name: name.into(),
        path: PathBuf::from(path),
        valid: true,
        external: false,
        missing: false,
        status: "Ready".into(),
        engine_version: None,
        checks: Vec::new(),
        requested_engine_packages: vec!["acacia-physics-3d".into()],
        engine_packages: vec!["acacia-physics-3d".into(), "acacia-render-3d".into()],
        platform_targets: Vec::new(),
        last_opened_unix,
    }
}

/// The editor `open` names as having its project open, since `SINCE`.
const SINCE: u64 = 1_700_000_000_000;

/// The rows `list` shows for `projects` while an editor has each project at
/// one of `open` open.
fn rows<'a>(list: &ProjectList, projects: &'a [ProjectInfo], open: &[&str]) -> Vec<ProjectRow<'a>> {
    list.rows(projects, |project| {
        open.iter()
            .any(|path| project.path == Path::new(path))
            .then_some(EditorOpen { since_ms: Some(SINCE) })
    })
}

/// Each row as its project's name, or as a header's section and count.
fn names(rows: &[ProjectRow<'_>]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            ProjectRow::Header { section, count } => format!("{} {count}", section.label()),
            ProjectRow::Project { project, .. } => project.name.clone(),
        })
        .collect()
}

#[test]
fn running_projects_come_first_under_their_own_header() {
    let projects = [
        project("alpha", "/p/alpha", Some(30)),
        project("beta", "/p/beta", Some(20)),
        project("gamma", "/p/gamma", Some(10)),
    ];
    let rows = rows(&ProjectList::default(), &projects, &["/p/beta"]);
    assert_eq!(names(&rows), ["Running 1", "beta", "Recent 2", "alpha", "gamma"]);
    assert_eq!(
        rows[1],
        ProjectRow::Project {
            project: &projects[1],
            open: Some(EditorOpen { since_ms: Some(SINCE) })
        }
    );
    assert_eq!(
        rows[3],
        ProjectRow::Project {
            project: &projects[0],
            open: None
        }
    );
}

#[test]
fn a_section_with_no_projects_has_no_header() {
    let projects = [project("alpha", "/p/alpha", None)];
    let list = ProjectList::default();
    assert_eq!(names(&rows(&list, &projects, &[])), ["Recent 1", "alpha"]);
    assert_eq!(names(&rows(&list, &projects, &["/p/alpha"])), ["Running 1", "alpha"]);
    assert!(rows(&list, &[], &[]).is_empty());
}

#[test]
fn last_opened_puts_the_latest_first_and_the_never_opened_last() {
    let projects = [
        project("never", "/p/never", None),
        project("old", "/p/old", Some(1)),
        project("Also-never", "/p/also", None),
        project("new", "/p/new", Some(9)),
    ];
    let list = ProjectList::default();
    assert_eq!(list.sort, ProjectSort::LastOpened);
    assert_eq!(
        names(&rows(&list, &projects, &[])),
        ["Recent 4", "new", "old", "Also-never", "never"]
    );
}

#[test]
fn name_sorts_ignoring_case() {
    let projects = [
        project("charlie", "/p/c", Some(9)),
        project("Bravo", "/p/b", None),
        project("alpha", "/p/a", Some(1)),
    ];
    let list = ProjectList {
        sort: ProjectSort::Name,
        ..Default::default()
    };
    assert_eq!(
        names(&rows(&list, &projects, &["/p/c"])),
        ["Running 1", "charlie", "Recent 2", "alpha", "Bravo"]
    );
}

#[test]
fn the_filter_matches_name_path_and_package_words_ignoring_case() {
    let mut other = project("Other", "/work/games/other", None);
    other.requested_engine_packages = vec!["acacia-audio".into()];
    other.engine_packages = vec!["acacia-audio".into()];
    let projects = [project("Shooter", "/p/shooter", Some(2)), other];
    let shown = |filter: &str| {
        let list = ProjectList {
            filter: filter.into(),
            ..Default::default()
        };
        names(&rows(&list, &projects, &[]))
    };
    assert_eq!(shown(""), ["Recent 2", "Shooter", "Other"]);
    assert_eq!(shown("shoot"), ["Recent 1", "Shooter"]);
    assert_eq!(shown("GAMES"), ["Recent 1", "Other"]);
    assert_eq!(shown("pkg:acacia-audio"), ["Recent 1", "Other"]);
    // A resolved package counts as much as a requested one.
    assert_eq!(shown("pkg:Render-3D"), ["Recent 1", "Shooter"]);
    // Every word has to match.
    assert_eq!(shown("shooter pkg:audio"), Vec::<String>::new());
    assert_eq!(shown("  other   pkg:audio "), ["Recent 1", "Other"]);
}

#[test]
fn sorts_name_their_select_keys() {
    let keys: Vec<_> = ProjectSort::ALL.iter().map(|sort| sort.name()).collect();
    assert_eq!(keys, ["last-opened", "name"]);
    assert_eq!(ProjectSort::default().label(), "Last opened");
}

#[test]
fn the_controller_lists_its_projects_with_the_live_sessions() {
    let root = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(root.path().join("user-data"));
    let mut controller = LauncherController::new(
        store,
        LauncherConfig {
            project_root: root.path().join("projects"),
            ..Default::default()
        },
        None,
    );
    let first = controller.create("first").unwrap();
    let second = controller.create("second").unwrap();
    let path = |project: &ProjectInfo| project.path.clone();
    let rows = |controller: &LauncherController| {
        controller
            .project_rows()
            .iter()
            .map(|row| match row {
                ProjectRow::Header { section, .. } => (None, Some(*section)),
                ProjectRow::Project { project, .. } => (Some(path(project)), None),
            })
            .collect::<Vec<(Option<PathBuf>, Option<ProjectSection>)>>()
    };
    let recent = rows(&controller);
    assert_eq!(recent[0], (None, Some(ProjectSection::Recent)));
    assert_eq!(recent.len(), 3);
    controller.filter_projects("SECOND");
    assert_eq!(controller.list().filter, "SECOND");
    assert_eq!(
        rows(&controller),
        [(None, Some(ProjectSection::Recent)), (Some(second.path.clone()), None)]
    );
    controller.filter_projects("");
    controller.sort_projects(ProjectSort::Name);
    assert_eq!(controller.list().sort, ProjectSort::Name);
    let named: Vec<_> = rows(&controller).into_iter().filter_map(|row| row.0).collect();
    assert_eq!(named, [first.path, second.path]);
}

#[test]
fn a_project_is_open_while_the_editor_of_its_session_runs() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = LauncherController::new(
        LauncherStore::at(root.path().join("user-data")),
        LauncherConfig {
            project_root: root.path().join("projects"),
            ..Default::default()
        },
        None,
    );
    let alive = controller.create("alive").unwrap();
    let exited = controller.create("exited").unwrap();
    controller.config.active_sessions = vec![
        EditorSession {
            project_path: alive.path.clone(),
            pid: std::process::id(),
        },
        EditorSession {
            project_path: exited.path.clone(),
            pid: exited_pid(),
        },
    ];

    // An editor no launcher left a startup report for opened at no known time.
    assert_eq!(controller.editor_open(&alive.path), Some(EditorOpen { since_ms: None }));
    assert_eq!(controller.editor_open(&exited.path), None);
    assert_eq!(
        names(&controller.project_rows()),
        ["Running 1", "alive", "Recent 1", "exited"]
    );
}

#[test]
fn an_editor_holding_the_lock_has_its_project_open_since_it_said_so() {
    let root = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(root.path().join("user-data"));
    let mut controller = LauncherController::new(
        store.clone(),
        LauncherConfig {
            project_root: root.path().join("projects"),
            ..Default::default()
        },
        None,
    );
    let project = controller.create("locked").unwrap();
    let lock = EditorLock::acquire(&project.path, HostMode::Live).unwrap();
    let report = StartupReport::to_dir(store.startup_files(&project.path), std::process::id()).unwrap();
    report.record(StartupEvent::Ready);
    let ready = store
        .startup_files(&project.path)
        .read_current()
        .unwrap()
        .and_then(|snapshot| snapshot.verdict)
        .map(|verdict| verdict.at_ms());

    assert_eq!(
        controller.editor_open(&project.path),
        Some(EditorOpen { since_ms: ready })
    );
    assert!(ready.is_some());
    drop(lock);
    assert_eq!(controller.editor_open(&project.path), None);

    // The snapshot an earlier editor left says nothing about this one.
    let another = std::process::id() + 1;
    let report = StartupReport::to_dir(store.startup_files(&project.path), another).unwrap();
    report.record(StartupEvent::Ready);
    let _lock = EditorLock::acquire(&project.path, HostMode::Headless).unwrap();
    assert_eq!(
        controller.editor_open(&project.path),
        Some(EditorOpen { since_ms: None })
    );
}
