use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::EditorHostErrorKind;
use acacia_editor_protocol::routes::api;
use acacia_launcher::config::ProjectRecord;
use acacia_project::scaffold::{ScaffoldOptions, create_project};

use super::*;

/// The launcher of a user whose folders, the one for projects among them,
/// are in `user_files`.
pub(crate) fn launcher_in(user_files: &Path) -> StoreLauncher {
    let launcher = StoreLauncher::new(AcaciaPaths::from_root(user_files));
    let config = LauncherConfig {
        project_root: user_files.join("projects"),
        ..LauncherConfig::default()
    };
    launcher.store.save_config(&config).unwrap();
    launcher
}

/// Make `projects` the ones opened last, as another program that shares the
/// files does.
pub(crate) fn list_as_recent(launcher: &StoreLauncher, projects: &[&Path]) {
    let mut config = launcher.store.load_config().unwrap().config;
    config.recent_projects = projects
        .iter()
        .map(|path| ProjectRecord {
            path: path.to_path_buf(),
            last_opened_unix: Some(1),
        })
        .collect();
    launcher.store.save_config(&config).unwrap();
}

/// A project in `folder`, by the path an editor that opens it shows.
fn project(folder: &Path, name: &str) -> PathBuf {
    let root = folder.join(name);
    create_project(&root, name, ScaffoldOptions::default()).unwrap();
    root.canonicalize().unwrap()
}

fn paths(projects: Vec<RecentProjectEntry>) -> Vec<PathBuf> {
    projects.into_iter().map(|project| project.path.into()).collect()
}

/// The editor has no list of its own: its session answers what the launcher
/// answers over the same files.
#[test]
fn the_editor_lists_the_projects_the_launcher_lists() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    let mut session = EditorSession::new().with_launcher(launcher.clone());
    for name in ["forest", "desert"] {
        session
            .record_opened_project(project(temp.path(), name))
            .unwrap()
            .expect("the project as the list shows it");
    }

    let list = EditorHostRequest::new(api::LAUNCHER_PROJECTS_LIST);
    let from_editor = EditorHost::new().dispatch(&mut session, list.clone());

    let Some(EditorHostValue::List(projects)) = &from_editor.value else {
        panic!("a list of projects: {from_editor:?}");
    };
    assert_eq!(projects.len(), 2);
    let from_launcher = routes::dispatch(
        &launcher.store,
        LauncherRoute::LauncherLauncherRecentProjects,
        &list,
        &AtomicBool::new(false),
    );
    assert_eq!(from_editor.value, from_launcher.value);
}

#[test]
fn a_project_the_editor_creates_is_the_launchers() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    let mut session = EditorSession::new().with_launcher(launcher.clone());
    let root = temp.path().join("forest");

    let create =
        EditorHostRequest::new(api::LAUNCHER_PROJECTS_CREATE).with_argument("path", root.display().to_string().into());
    let created = EditorHost::new().dispatch(&mut session, create);

    assert_eq!(created.error, None);
    assert!(root.join("acacia.toml").is_file());
    assert!(session.project_path().is_empty(), "creating a project does not open it");
    let listed = launcher.store.load_config().unwrap().config.known_projects;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path.canonicalize().unwrap(), root.canonicalize().unwrap());
}

#[test]
fn the_recent_projects_are_the_ones_editors_opened_with_the_last_first() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    let forest = project(temp.path(), "forest");
    let desert = project(temp.path(), "desert");

    for opened in [&forest, &desert, &forest] {
        launcher.record_opened_project(opened).unwrap();
    }
    assert_eq!(paths(launcher.recent_projects()), [forest.clone(), desert.clone()]);
    assert_eq!(launcher.recent_projects()[0].name, "forest");

    std::fs::remove_file(forest.join("acacia.toml")).unwrap();
    launcher.prune_recent_projects().unwrap();
    assert_eq!(paths(launcher.recent_projects()), [desert]);

    launcher.clear_recent_projects().unwrap();
    assert!(launcher.recent_projects().is_empty());
}

/// An open project shows its folder without symlinks, and the Project menu
/// finds it among the recent projects by that path.
#[cfg(unix)]
#[test]
fn a_recent_project_is_spelled_as_an_open_one_is() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    let forest = project(temp.path(), "forest");
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&forest, &link).unwrap();
    let gone = temp.path().join("gone");

    list_as_recent(&launcher, &[&link, &gone]);

    assert_eq!(paths(launcher.recent_projects()), [forest, gone]);
}

/// Only a program's own start finds the user's launcher. Everything else
/// is handed one, so no test reads or writes the user's projects.
#[test]
fn only_the_programs_reach_the_launcher_of_the_user() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let discoveries = [
        concat!("Launcher", "Store::discover("),
        concat!("Store", "Launcher::discover("),
    ];
    let programs = [
        "acacia-cli/src/main.rs",
        "acacia-editor-cli/src/host.rs",
        "acacia-editor-host/src/launcher.rs",
        "acacia-launcher-app/src/lib.rs",
    ];
    let dock_call = concat!("create", "_dock(");
    let dock_definition = concat!("fn create", "_dock(");
    let mut violations = Vec::new();

    for path in rust_sources(crates) {
        let source = std::fs::read_to_string(&path).unwrap();
        let relative = path.strip_prefix(crates).unwrap();
        let finds_the_launcher = discoveries.iter().any(|discovery| source.contains(discovery));
        if finds_the_launcher && !programs.iter().any(|program| relative == Path::new(program)) {
            violations.push(format!("{} finds the user's launcher", relative.display()));
        }
        let dock_calls = source.matches(dock_call).count() - source.matches(dock_definition).count();
        if dock_calls > 0 && relative != Path::new("acacia-editor-app/src/services.rs") {
            violations.push(format!(
                "{} builds the editor's dock from the user's folders",
                relative.display()
            ));
        }
    }

    assert!(violations.is_empty(), "{violations:#?}");
}

fn rust_sources(root: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    pending.push(path);
                }
            } else if name.ends_with(".rs") {
                sources.push(path);
            }
        }
    }
    sources
}

/// The test program ships with no editor, so a start gets as far as looking for
/// one beside it.
#[test]
fn a_start_goes_to_the_launcher_with_its_project() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    let start = |project: &Path| {
        let request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START)
            .with_argument("project", project.display().to_string().into())
            .with_argument("headless", true.into());
        launcher.start_editor(&request).err().unwrap().kind
    };

    assert_eq!(
        start(&project(temp.path(), "forest")),
        EditorHostErrorKind::ExternalTool
    );
    assert_eq!(start(&temp.path().join("missing")), EditorHostErrorKind::Project);
}

#[test]
fn a_program_that_ships_without_the_cli_hosts_no_headless_editor() {
    let temp = tempfile::tempdir().unwrap();
    let forest = project(temp.path(), "forest");

    let error = host_headless(forest, None, None).unwrap_err();

    assert_eq!(error.kind, EditorHostErrorKind::ExternalTool);
}
