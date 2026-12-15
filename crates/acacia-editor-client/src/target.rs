use crate::EditorClient;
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
    pub(crate) fn validate(&self, record: &SessionRegistration) -> Result<(), String> {
        if record.mode != self.mode.as_str() {
            return Err(format!(
                "Expected a {} host; endpoint reports {:?}",
                self.mode.as_str(),
                record.mode
            ));
        }
        if let Some(expected) = &self.session {
            if record.session != *expected {
                return Err("The selected editor session changed; select its new identity explicitly".into());
            }
        }
        if let Some(project) = &self.project {
            let actual = record
                .project
                .as_deref()
                .ok_or("The selected session has no open project")?;
            if canonical(project)? != canonical(actual)? {
                return Err("The selected editor session has a different project open".into());
            }
        }
        Ok(())
    }
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub async fn resolve_target(socket: Option<PathBuf>, target: Target) -> Result<EditorClient, String> {
    if let Some(socket) = socket {
        return Ok(EditorClient::targeted(socket, target));
    }
    let hint = match target.mode {
        HostMode::Live => "Open this project in the editor, or select its --socket explicitly",
        HostMode::Headless => "Start one with acacia editor headless --project <path> run session.start",
    };
    let mut matches = registered_sessions(&target).await?;
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(format!(
            "No matching {} editor session is running. {hint}",
            target.mode.as_str()
        )),
        _ => Err("Multiple editor sessions match; specify --session or --socket".into()),
    }
}

/// The running sessions `target` matches among those its project has registered.
/// Finding none is an answer here; [`resolve_target`] is what makes it an error.
pub async fn registered_sessions(target: &Target) -> Result<Vec<EditorClient>, String> {
    let project = target
        .project
        .as_ref()
        .ok_or("Select an editor with --project or --socket")?;
    let directory = sessions_dir(project);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", directory.display())),
    };
    let mut matches = Vec::new();
    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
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
