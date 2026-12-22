use crate::{EditorClient, EditorClientError};
use acacia_editor_protocol::agentic::SessionRegistration;
use acacia_editor_protocol::editor_lock::{find_editor, HostMode};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Target {
    pub mode: HostMode,
    pub project: Option<PathBuf>,
    pub session: Option<String>,
}

impl Target {
    pub(crate) fn validate(&self, record: &SessionRegistration) -> Result<(), EditorClientError> {
        if record.mode != self.mode.as_str() {
            return Err(EditorClientError::WrongHostMode {
                expected: self.mode,
                actual: record.mode.clone(),
            });
        }
        if let Some(expected) = &self.session {
            if record.session != *expected {
                return Err(EditorClientError::SessionIdMismatch);
            }
        }
        if let Some(project) = &self.project {
            let actual = record
                .project
                .as_deref()
                .ok_or(EditorClientError::SessionHasNoProject)?;
            if canonical(project)? != canonical(actual)? {
                return Err(EditorClientError::DifferentProjectOpen);
            }
        }
        Ok(())
    }
}

fn canonical(path: &Path) -> Result<PathBuf, EditorClientError> {
    path.canonicalize()
        .map_err(|source| EditorClientError::CanonicalizePath {
            path: path.to_path_buf(),
            source,
        })
}

/// The editor `target` names: the one that answers on `socket`, or else the one
/// that has the project open. The editor's own answer is checked against
/// `target` before each targeted request.
pub fn resolve_target(socket: Option<PathBuf>, target: Target) -> Result<EditorClient, EditorClientError> {
    if let Some(socket) = socket {
        return Ok(EditorClient::targeted(socket, target));
    }
    let project = target
        .project
        .as_ref()
        .ok_or(EditorClientError::MissingTargetSelector)?;
    let open = find_editor(project).map_err(|source| EditorClientError::EditorLock {
        project: project.clone(),
        source,
    })?;
    let endpoint = open
        .and_then(|editor| editor.record)
        .filter(|record| record.mode == target.mode)
        .and_then(|record| record.endpoint)
        .filter(|endpoint| {
            target
                .session
                .as_ref()
                .is_none_or(|session| *session == endpoint.session)
        });
    match endpoint {
        Some(endpoint) => Ok(EditorClient::targeted(endpoint.socket, target)),
        None => Err(EditorClientError::NoMatchingSession { mode: target.mode }),
    }
}

#[cfg(test)]
#[path = "tests/target.rs"]
mod tests;
