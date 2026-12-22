use std::path::PathBuf;

use acacia_editor_protocol::routes::api;

use super::*;
use crate::host::EditorHost;
use crate::session::EditorSession;

/// A launcher that lists projects in a file of its own, one folder to a line
/// with the one opened last first. It answers a route with the route's name,
/// and `Register` and a start put their project on the list too.
#[derive(Debug)]
pub(crate) struct FileLauncher {
    file: PathBuf,
}

impl FileLauncher {
    pub(crate) fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    fn folders(&self) -> Vec<String> {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    fn write(&self, folders: &[String]) -> Result<(), EditorHostError> {
        std::fs::write(&self.file, folders.join("\n")).map_err(|error| EditorHostError {
            kind: EditorHostErrorKind::IO,
            message: error.to_string(),
        })
    }
}

impl SessionLauncher for FileLauncher {
    fn dispatch(&self, route: LauncherRoute, request: &EditorHostRequest) -> EditorHostResponse {
        if route == LauncherRoute::LauncherLauncherRegisterExistingProject {
            let path = request.arguments["path"].as_str().unwrap();
            self.record_opened_project(Path::new(path)).unwrap();
        }
        EditorHostResponse::success(Some(request.api.as_str().into()))
    }

    fn start_editor(&self, request: &EditorHostRequest) -> Result<Box<dyn EditorStart>, EditorHostError> {
        let project = request.arguments["project"].as_str().unwrap();
        let listed = self.record_opened_project(Path::new(project))?;
        Ok(Box::new(|_stop: &AtomicBool, report: &dyn Fn(f32, &str)| {
            report(0.5, "Open project");
            Ok(StartedEditor {
                message: "The editor is ready.".into(),
                result: listed,
            })
        }))
    }

    fn recents_file(&self) -> PathBuf {
        self.file.clone()
    }

    fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        self.folders()
            .into_iter()
            .map(|path| RecentProjectEntry {
                name: Path::new(&path).file_name().unwrap().to_string_lossy().into_owned(),
                path,
            })
            .collect()
    }

    fn record_opened_project(&self, project: &Path) -> Result<EditorHostValue, EditorHostError> {
        let project = project.display().to_string();
        let mut folders = self.folders();
        folders.retain(|folder| *folder != project);
        folders.insert(0, project.clone());
        self.write(&folders)?;
        Ok(project.into())
    }

    fn prune_recent_projects(&self) -> Result<(), EditorHostError> {
        let mut folders = self.folders();
        folders.retain(|folder| Path::new(folder).is_dir());
        self.write(&folders)
    }

    fn clear_recent_projects(&self) -> Result<(), EditorHostError> {
        self.write(&[])
    }
}

fn start_forest() -> EditorHostRequest {
    EditorHostRequest::new(api::LAUNCHER_EDITOR_START).with_argument("project", "/work/forest".into())
}

/// A request the host accepts for each Launcher route.
fn requests() -> [EditorHostRequest; 8] {
    let on_a_path = |api| EditorHostRequest::new(api).with_argument("path", "/work/forest".into());
    [
        EditorHostRequest::new(api::LAUNCHER_PROJECTS_LIST),
        EditorHostRequest::new(api::LAUNCHER_SETTINGS_GET),
        EditorHostRequest::new(api::LAUNCHER_SETTINGS_SET).with_argument("graphicsBackend", "wgpu".into()),
        on_a_path(api::LAUNCHER_PROJECTS_CHECK),
        on_a_path(api::LAUNCHER_PROJECTS_CREATE),
        on_a_path(api::LAUNCHER_PROJECTS_REGISTER),
        on_a_path(api::LAUNCHER_PROJECTS_REMOVE),
        start_forest(),
    ]
}

#[test]
fn a_sessions_launcher_answers_every_launcher_route() {
    let temp = tempfile::tempdir().unwrap();
    let host = EditorHost::new();
    let mut session = EditorSession::new().with_launcher(FileLauncher::new(temp.path().join("recents")));

    for request in requests() {
        let answer = host.dispatch(&mut session, request.clone());
        assert_eq!(answer.error, None, "{}", request.api);
        assert_eq!(answer.value, Some(request.api.as_str().into()));
    }
}

#[test]
fn without_a_launcher_its_routes_say_what_is_missing() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();

    for request in requests() {
        let error = host.dispatch(&mut session, request.clone()).error.expect("no launcher");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(error.message.contains(&request.api), "{}", error.message);
    }
    session.prune_recent_projects().unwrap();
    session.clear_recent_projects().unwrap();
    assert!(session.recent_projects().is_empty());
}

#[test]
fn what_a_route_does_to_the_recent_projects_shows_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let host = EditorHost::new();
    let mut session = EditorSession::new().with_launcher(FileLauncher::new(temp.path().join("recents")));

    let register = EditorHostRequest::new(api::LAUNCHER_PROJECTS_REGISTER).with_argument("path", "/work/forest".into());
    assert!(host.dispatch(&mut session, register).is_success());

    let forest = RecentProjectEntry {
        name: "forest".into(),
        path: "/work/forest".into(),
    };
    assert_eq!(session.recent_projects(), [forest]);
    session.prune_recent_projects().unwrap();
    assert!(session.recent_projects().is_empty(), "the folder is not there");
}

/// The project is on the list as soon as its editor starts, before that is
/// ready.
#[test]
fn a_started_editors_project_is_a_recent_one_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = EditorSession::new().with_launcher(FileLauncher::new(temp.path().join("recents")));

    let start = session.start_editor(&start_forest()).unwrap();

    assert_eq!(session.recent_projects()[0].path, "/work/forest");
    let reports = std::cell::RefCell::new(Vec::new());
    let started = start.follow(&AtomicBool::new(false), &|fraction, step| {
        reports.borrow_mut().push((fraction, step.to_owned()));
    });
    assert_eq!(reports.into_inner(), [(0.5, "Open project".to_owned())]);
    assert_eq!(
        started,
        Ok(StartedEditor {
            message: "The editor is ready.".into(),
            result: "/work/forest".into(),
        })
    );
    assert!(session.project_path().is_empty(), "the session keeps its own project");
}

#[test]
fn an_editor_the_launcher_does_not_start_gives_its_reason() {
    let temp = tempfile::tempdir().unwrap();
    let no_folder = temp.path().join("missing").join("recents");
    let mut listless = EditorSession::new().with_launcher(FileLauncher::new(no_folder));
    let mut alone = EditorSession::new();

    let unwritten = listless.start_editor(&start_forest()).err().unwrap();
    let missing = alone.start_editor(&start_forest()).err().unwrap();

    assert_eq!(unwritten.kind, EditorHostErrorKind::IO);
    assert_eq!(missing.kind, EditorHostErrorKind::State);
    assert!(
        missing.message.contains(api::LAUNCHER_EDITOR_START),
        "{}",
        missing.message
    );
}

#[test]
fn a_launcher_equals_only_itself() {
    let launcher = LauncherHandle::new(FileLauncher::new("recents"));

    assert_eq!(launcher, launcher.clone());
    assert_ne!(launcher, LauncherHandle::new(FileLauncher::new("recents")));
    assert_ne!(launcher, LauncherHandle::default());
    assert_eq!(LauncherHandle::default(), LauncherHandle::default());
}
