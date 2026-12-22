use crate::{EditorClient, EditorClientError};
use acacia_editor_protocol::agentic::SessionRegistration;
use acacia_editor_protocol::editor_lock::find_editor;
use std::path::{Path, PathBuf};

/// What a targeted client expects of the editor behind its socket.
#[derive(Clone, Debug)]
pub(crate) struct Target {
    /// The project the editor must have open; without one, any editor will do.
    pub(crate) project: Option<PathBuf>,
}

impl Target {
    pub(crate) fn validate(&self, record: &SessionRegistration) -> Result<(), EditorClientError> {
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

/// The editor that answers on `socket`, or else the one that has `project`
/// open, windowed or headless. With both, the editor behind the socket must
/// have that project open, which its own answer tells before each request.
pub fn resolve_target(socket: Option<PathBuf>, project: Option<PathBuf>) -> Result<EditorClient, EditorClientError> {
    if let Some(socket) = socket {
        return Ok(EditorClient::targeted(socket, project));
    }
    let project = project.ok_or(EditorClientError::MissingTargetSelector)?;
    let editor = match find_editor(&project) {
        Ok(Some(editor)) => editor,
        Ok(None) => return Err(EditorClientError::NoOpenEditor { project }),
        Err(source) => return Err(EditorClientError::EditorLock { project, source }),
    };
    match editor.record.as_ref().and_then(|record| record.endpoint.as_ref()) {
        Some(endpoint) => Ok(EditorClient::targeted(endpoint.socket.clone(), Some(project))),
        None => Err(EditorClientError::EditorNotAnswering { project, editor }),
    }
}

#[cfg(test)]
#[path = "tests/target.rs"]
mod tests;
