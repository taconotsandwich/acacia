//! The editor lock of the project a session has open.

use std::io;
use std::path::Path;

use acacia_editor_protocol::editor_lock::{EditorLock, EditorPresence};

use super::{EditorProjectError, lifecycle::normalize_project_dir};

/// The editor lock a session keeps on the project it has open. It belongs to
/// the editor process that hosts the session; the default one belongs to none
/// and locks nothing.
#[derive(Debug, Default)]
pub struct ProjectLock {
    presence: Option<EditorPresence>,
}

/// The lock of a project that is about to become the open one. Dropping it
/// lets that project go.
pub(crate) struct ProjectClaim {
    /// `None` when the session holds this lock already, or takes none at all.
    lock: Option<EditorLock>,
}

impl ProjectLock {
    /// The lock of a session that the editor process `presence` stands for
    /// hosts.
    pub fn of(presence: EditorPresence) -> Self {
        Self {
            presence: Some(presence),
        }
    }

    /// The editor process that hosts the session.
    pub fn presence(&self) -> Option<&EditorPresence> {
        self.presence.as_ref()
    }

    /// Take the lock of the project at `path`, beside the one held. A path
    /// that names no project claims nothing, and opening it says why.
    pub(crate) fn claim(&self, path: &Path) -> Result<ProjectClaim, EditorProjectError> {
        let lock = match (&self.presence, normalize_project_dir(path)) {
            (Some(presence), Ok(project_dir))
                if acacia_project::manifest::find_project_manifest(&project_dir).is_ok() =>
            {
                presence.claim(&project_dir)?
            }
            _ => None,
        };
        Ok(ProjectClaim { lock })
    }

    /// Hold the claimed lock in place of the one held so far. The locks change
    /// hands even when the record of the project could not be written.
    pub(crate) fn hold(&self, claim: ProjectClaim) -> io::Result<()> {
        match (&self.presence, claim.lock) {
            (Some(presence), Some(lock)) => presence.hold(lock),
            _ => Ok(()),
        }
    }
}
