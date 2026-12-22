use std::path::PathBuf;

use acacia_editor_protocol::routes::api;

use super::*;
use crate::host::EditorHost;
use crate::session::EditorSession;

/// A launcher that lists projects in a file of its own, one folder to a line
/// with the one opened last first. It answers a route with the route's name,
/// and `Register` puts its project on the list too.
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

/// A request the host accepts for each Launcher route but `Editor.Start`.
fn requests() -> [EditorHostRequest; 7] {
    let on_a_path = |api| EditorHostRequest::new(api).with_argument("path", "/work/forest".into());
    [
        EditorHostRequest::new(api::LAUNCHER_PROJECTS_LIST),
        EditorHostRequest::new(api::LAUNCHER_SETTINGS_GET),
        EditorHostRequest::new(api::LAUNCHER_SETTINGS_SET).with_argument("graphicsBackend", "wgpu".into()),
        on_a_path(api::LAUNCHER_PROJECTS_CHECK),
        on_a_path(api::LAUNCHER_PROJECTS_CREATE),
        on_a_path(api::LAUNCHER_PROJECTS_REGISTER),
        on_a_path(api::LAUNCHER_PROJECTS_REMOVE),
    ]
}

#[test]
fn a_sessions_launcher_answers_every_launcher_route_but_a_start() {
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

/// The list is written before the project is, so an open that the launcher
/// refuses leaves the session on the project it has.
#[test]
fn a_project_the_launcher_cannot_list_is_not_opened() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("forest");
    EditorSession::create_project(&project, None).unwrap();
    let no_folder = temp.path().join("missing").join("recents");
    let mut session = EditorSession::new().with_launcher(FileLauncher::new(no_folder));

    let start =
        EditorHostRequest::new(api::LAUNCHER_EDITOR_START).with_argument("path", project.display().to_string().into());
    let error = EditorHost::new().dispatch(&mut session, start).error.unwrap();

    assert_eq!(error.kind, EditorHostErrorKind::IO);
    assert!(error.message.starts_with("Open project failed: "), "{}", error.message);
    assert!(session.project_path().is_empty());
}

#[test]
fn a_launcher_equals_only_itself() {
    let launcher = LauncherHandle::new(FileLauncher::new("recents"));

    assert_eq!(launcher, launcher.clone());
    assert_ne!(launcher, LauncherHandle::new(FileLauncher::new("recents")));
    assert_ne!(launcher, LauncherHandle::default());
    assert_eq!(LauncherHandle::default(), LauncherHandle::default());
}
