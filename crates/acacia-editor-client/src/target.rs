use crate::{EditorClient, EditorClientError};
use acacia_editor_protocol::agentic::{sessions_dir, SessionRegistration};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HostMode {
    Live,
    Headless,
}

impl HostMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Headless => "headless",
        }
    }
}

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

pub async fn resolve_target(socket: Option<PathBuf>, target: Target) -> Result<EditorClient, EditorClientError> {
    if let Some(socket) = socket {
        return Ok(EditorClient::targeted(socket, target));
    }
    let mut matches = registered_sessions(&target).await?;
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(EditorClientError::NoMatchingSession { mode: target.mode }),
        _ => Err(EditorClientError::MultipleMatchingSessions),
    }
}

/// The running sessions `target` matches among those its project has registered.
/// Finding none is an answer here; [`resolve_target`] is what makes it an error.
pub async fn registered_sessions(target: &Target) -> Result<Vec<EditorClient>, EditorClientError> {
    let project = target
        .project
        .as_ref()
        .ok_or(EditorClientError::MissingTargetSelector)?;
    let directory = sessions_dir(project);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(EditorClientError::ReadSessionsDir {
                path: directory,
                source,
            });
        }
    };
    let mut matches = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|source| EditorClientError::ReadSessionsDir {
                path: directory.clone(),
                source,
            })?
            .path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let record: SessionRegistration = match std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            Some(record) => record,
            None => continue,
        };
        if target.validate(&record).is_err() {
            continue;
        }
        let Some(socket) = record.socket else {
            continue;
        };
        let mut candidate = EditorClient::targeted(socket, target.clone());
        if tokio::time::timeout(
            std::time::Duration::from_secs(2),
            candidate.invoke(
                acacia_editor_protocol::routes::api::AGENTIC_SESSION,
                serde_json::json!({}),
            ),
        )
        .await
        .is_ok_and(|result| result.is_ok_and(|response| response.is_success()))
        {
            matches.push(candidate);
        }
    }
    Ok(matches)
}
