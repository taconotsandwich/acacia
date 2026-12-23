use std::path::{Path, PathBuf};
use std::sync::Mutex;

use acacia_editor_protocol::EditorHostErrorKind;

use super::*;
use crate::session::EditorSession;

/// A launcher that lists projects in a file of its own, one folder to a line
/// with the one opened last first. It answers a request for the list at once,
/// and forgets at once, writing nothing when the folder of its file is missing.
#[derive(Debug)]
pub(crate) struct FileLauncher {
    file: PathBuf,
    read: Mutex<Option<Vec<RecentProjectEntry>>>,
    failures: Mutex<Vec<EditorHostError>>,
}

impl FileLauncher {
    pub(crate) fn new(file: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            read: Mutex::new(None),
            failures: Mutex::new(Vec::new()),
        }
    }

    /// Put `project` on the list as the project opened last.
    pub(crate) fn list(&self, project: &Path) {
        let project = project.display().to_string();
        let mut folders = self.folders();
        folders.retain(|folder| *folder != project);
        folders.insert(0, project);
        self.write(&folders).unwrap();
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
    fn recents_file(&self) -> PathBuf {
        self.file.clone()
    }

    fn request_recent_projects(&self) {
        let recents = self
            .folders()
            .into_iter()
            .map(|path| RecentProjectEntry {
                name: Path::new(&path).file_name().unwrap().to_string_lossy().into_owned(),
                path,
            })
            .collect();
        *self.read.lock().unwrap() = Some(recents);
    }

    fn take_recent_projects(&self) -> Option<Vec<RecentProjectEntry>> {
        self.read.lock().unwrap().take()
    }

    fn forget_recent_projects(&self, missing_only: bool) {
        let mut folders = self.folders();
        folders.retain(|folder| missing_only && Path::new(folder).is_dir());
        if let Err(error) = self.write(&folders) {
            self.failures.lock().unwrap().push(error);
        }
    }

    fn take_forget_error(&self) -> Option<EditorHostError> {
        self.failures.lock().unwrap().pop()
    }
}

#[test]
fn without_a_launcher_there_is_no_list_to_change() {
    let mut session = EditorSession::new();

    session.prune_recent_projects();
    session.clear_recent_projects();

    assert!(!session.reread_recent_projects());
    assert!(session.recent_projects().is_empty());
}

#[test]
fn pruning_drops_the_projects_that_would_not_open_and_shows_once_the_file_moves() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = FileLauncher::new(temp.path().join("recents"));
    let kept = temp.path().join("kept");
    EditorSession::create_project(&kept, None).unwrap();
    launcher.list(&kept);
    launcher.list(&temp.path().join("gone"));
    let mut session = EditorSession::new().with_launcher(launcher);
    assert_eq!(session.recent_projects().len(), 2);

    session.prune_recent_projects();
    session.reread_recent_projects();

    let recents = session.recent_projects();
    assert_eq!(recents.len(), 1);
    assert_eq!(Path::new(&recents[0].path), kept);
}

#[test]
fn clearing_forgets_every_recent_project() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = FileLauncher::new(temp.path().join("recents"));
    launcher.list(&temp.path().join("forest"));
    let mut session = EditorSession::new().with_launcher(launcher);
    assert_eq!(session.recent_projects().len(), 1);

    session.clear_recent_projects();
    session.reread_recent_projects();

    assert!(session.recent_projects().is_empty());
}

#[test]
fn a_forgetting_that_fails_is_told_on_the_console() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = FileLauncher::new(temp.path().join("missing").join("recents"));
    let mut session = EditorSession::new().with_launcher(launcher);

    session.clear_recent_projects();
    session.reread_recent_projects();

    let console = session.snapshot().console_entries;
    assert!(
        console
            .iter()
            .any(|entry| entry.message.contains("Could not forget the recent projects")),
        "{console:?}"
    );
}
