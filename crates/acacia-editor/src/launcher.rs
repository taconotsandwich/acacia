//! The launcher an editor session keeps its projects on.
//!
//! The project list belongs to the launcher, which every program on the
//! machine shares, and this crate does not reach it. The program that hosts
//! the session hands it a [`SessionLauncher`]; a session without one opens
//! projects all the same and shows no list of them. Opening a project and
//! putting it on the list is the launcher's own work, which the session leaves
//! to the `acacia` command line.

use std::path::PathBuf;
use std::sync::Arc;

use acacia_editor_protocol::EditorHostError;

use crate::session::EditorSession;

/// A project opened before, as a menu of them shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecentProjectEntry {
    pub name: String,
    /// The project's folder, spelled as an open project's is.
    pub path: String,
}

/// The launcher's project list as an editor session calls it. Each call
/// returns at once and the work goes on beside the session's own thread, which
/// takes the answer on a later tick. Calls can overlap.
pub trait SessionLauncher: std::fmt::Debug + Send + Sync {
    /// The file that changes whenever the recent projects do.
    fn recents_file(&self) -> PathBuf;

    /// Start reading the projects opened last. A request made while another
    /// read goes on is answered by one more read after it.
    fn request_recent_projects(&self);

    /// The projects opened last, the latest first, as the last read that ended
    /// found them, once; `None` when no read has ended since.
    fn take_recent_projects(&self) -> Option<Vec<RecentProjectEntry>>;

    /// Start forgetting which projects were opened last, or with `missing_only`
    /// only those that would not open any more. The list keeps every project.
    fn forget_recent_projects(&self, missing_only: bool);

    /// Why a forgetting failed, once for each that did.
    fn take_forget_error(&self) -> Option<EditorHostError>;

    /// Wake `waker` once a read or a forgetting that finished on another
    /// thread has something for the session to take.
    fn set_waker(&self, waker: std::task::Waker) {
        let _ = waker;
    }
}

/// The launcher a session was given, if any.
#[derive(Debug, Default)]
pub(crate) struct LauncherHandle(Option<Arc<dyn SessionLauncher>>);

impl LauncherHandle {
    pub(crate) fn new(launcher: impl SessionLauncher + 'static) -> Self {
        Self(Some(Arc::new(launcher)))
    }

    pub(crate) fn get(&self) -> Option<&dyn SessionLauncher> {
        self.0.as_deref()
    }
}

/// The session's calls on its launcher.
impl EditorSession {
    /// The file that changes whenever the recent projects do, when the
    /// session has a launcher.
    pub fn recents_file(&self) -> Option<PathBuf> {
        self.launcher().get().map(SessionLauncher::recents_file)
    }

    /// Have the launcher wake `waker` when a read or a forgetting finishes
    /// on another thread.
    pub fn wake_on_launcher(&self, waker: std::task::Waker) {
        if let Some(launcher) = self.launcher().get() {
            launcher.set_waker(waker);
        }
    }

    /// Start dropping the recent projects that would not open any more.
    /// Without a launcher there are none.
    pub fn prune_recent_projects(&mut self) {
        self.forget_recent_projects(true);
    }

    /// Start forgetting the recent projects.
    pub fn clear_recent_projects(&mut self) {
        self.forget_recent_projects(false);
    }

    fn forget_recent_projects(&mut self, missing_only: bool) {
        if let Some(launcher) = self.launcher().get() {
            launcher.forget_recent_projects(missing_only);
        }
    }
}

#[cfg(test)]
#[path = "tests/launcher.rs"]
pub(crate) mod tests;
