//! The launcher an editor session keeps its projects on.
//!
//! The project list belongs to the launcher, which every program on the
//! machine shares, and this crate does not reach it. The program that hosts
//! the session hands it a [`SessionLauncher`]; a session without one opens
//! projects all the same and keeps no list of them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use acacia_editor_protocol::routes::LauncherRoute;
use acacia_editor_protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use crate::session::EditorSession;

/// A project opened before, as a menu of them shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecentProjectEntry {
    pub name: String,
    /// The project's folder, spelled as an open project's is.
    pub path: String,
}

/// An editor the launcher started, as the job of its start ends.
#[derive(Clone, Debug, PartialEq)]
pub struct StartedEditor {
    pub message: String,
    pub result: EditorHostValue,
}

/// An editor the launcher started that is not known to be ready yet. Dropping
/// it leaves the editor running.
pub trait EditorStart: Send {
    /// Block until the editor is ready. `report` is told how far the start is,
    /// from 0 to 1, and the step it is on; setting `stop` stops the editor.
    fn follow(self: Box<Self>, stop: &AtomicBool, report: &dyn Fn(f32, &str))
    -> Result<StartedEditor, EditorHostError>;
}

impl<F> EditorStart for F
where
    F: FnOnce(&AtomicBool, &dyn Fn(f32, &str)) -> Result<StartedEditor, EditorHostError> + Send,
{
    fn follow(
        self: Box<Self>,
        stop: &AtomicBool,
        report: &dyn Fn(f32, &str),
    ) -> Result<StartedEditor, EditorHostError> {
        self(stop, report)
    }
}

/// The launcher as an editor session calls it. A query is answered beside
/// the session's own thread, so calls can overlap.
pub trait SessionLauncher: std::fmt::Debug + Send + Sync {
    /// Answer `request` for `route`. `Editor.Start` is answered once the
    /// editor is ready; [`Self::start_editor`] answers before that.
    fn dispatch(&self, route: LauncherRoute, request: &EditorHostRequest) -> EditorHostResponse;

    /// Start the editor `request` asks `Editor.Start` for.
    fn start_editor(&self, request: &EditorHostRequest) -> Result<Box<dyn EditorStart>, EditorHostError>;

    /// The file that changes whenever the recent projects do.
    fn recents_file(&self) -> PathBuf;

    /// The projects opened last, the latest first.
    fn recent_projects(&self) -> Vec<RecentProjectEntry>;

    /// Put `project` on the list as the project opened last, and answer it as
    /// the list shows it.
    fn record_opened_project(&self, project: &Path) -> Result<EditorHostValue, EditorHostError>;

    /// Drop the recent projects that would not open any more.
    fn prune_recent_projects(&self) -> Result<(), EditorHostError>;

    fn clear_recent_projects(&self) -> Result<(), EditorHostError>;
}

/// The launcher a session was given, if any, which every snapshot of the
/// session carries. Two are equal when they are the same launcher.
#[derive(Clone, Debug, Default)]
pub struct LauncherHandle(Option<Arc<dyn SessionLauncher>>);

impl LauncherHandle {
    pub(crate) fn new(launcher: impl SessionLauncher + 'static) -> Self {
        Self(Some(Arc::new(launcher)))
    }

    pub(crate) fn get(&self) -> Option<&dyn SessionLauncher> {
        self.0.as_deref()
    }

    pub(crate) fn dispatch(&self, route: LauncherRoute, request: &EditorHostRequest) -> EditorHostResponse {
        match self.get() {
            Some(launcher) => launcher.dispatch(route, request),
            None => {
                let error = missing_launcher(request);
                EditorHostResponse::error(error.kind, error.message)
            }
        }
    }
}

fn missing_launcher(request: &EditorHostRequest) -> EditorHostError {
    EditorHostError {
        kind: EditorHostErrorKind::State,
        message: format!(
            "'{}' needs the launcher's project list, and this editor runs without it.",
            request.api
        ),
    }
}

impl PartialEq for LauncherHandle {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(launcher), Some(other)) => Arc::ptr_eq(launcher, other),
            (None, None) => true,
            _ => false,
        }
    }
}

/// The session's calls on its launcher. They answer in the protocol's types,
/// which the session's own modules do not use.
impl EditorSession {
    /// Answer `request` for a Launcher route. `Editor.Start` holds the session
    /// until the editor is ready; [`Self::start_editor`] does not.
    pub fn dispatch_launcher_route(&mut self, route: LauncherRoute, request: &EditorHostRequest) -> EditorHostResponse {
        let response = self.launcher().dispatch(route, request);
        self.reread_recents();
        response
    }

    /// Have the launcher start the editor `request` asks `Editor.Start` for.
    pub fn start_editor(&mut self, request: &EditorHostRequest) -> Result<Box<dyn EditorStart>, EditorHostError> {
        self.write_recents(|launcher| launcher.start_editor(request))?
            .ok_or_else(|| missing_launcher(request))
    }

    /// Put the project at `path` on the launcher's list as the project opened
    /// last, and answer it as the list shows it: `None` without a launcher.
    pub fn record_opened_project(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<Option<EditorHostValue>, EditorHostError> {
        self.write_recents(|launcher| launcher.record_opened_project(path.as_ref()))
    }

    /// Drop the recent projects that would not open any more.
    pub fn prune_recent_projects(&mut self) -> Result<(), EditorHostError> {
        self.write_recents(|launcher| launcher.prune_recent_projects())
            .map(Option::unwrap_or_default)
    }

    pub fn clear_recent_projects(&mut self) -> Result<(), EditorHostError> {
        self.write_recents(|launcher| launcher.clear_recent_projects())
            .map(Option::unwrap_or_default)
    }

    /// Make a launcher call that can rewrite the recents, then read them
    /// again so the next snapshot shows what it wrote. Without a launcher
    /// there is nothing to call.
    fn write_recents<T>(
        &mut self,
        write: impl FnOnce(&dyn SessionLauncher) -> Result<T, EditorHostError>,
    ) -> Result<Option<T>, EditorHostError> {
        let result = self.launcher().get().map(write).transpose();
        self.reread_recents();
        result
    }
}

#[cfg(test)]
#[path = "tests/launcher.rs"]
pub(crate) mod tests;
