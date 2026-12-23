use crate::{EditorClient, EditorClientError};
use acacia_editor_protocol::agentic::{refusal_of, SessionRegistration};
use acacia_editor_protocol::editor_lock::{find_editor, EditorRecord, HostMode, OpenEditor};
use acacia_editor_protocol::EditorHostResponse;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::Instant;

/// How long a request waits for an editor that is starting, closing or
/// reloading to take it.
const SETTLE_WAIT: Duration = Duration::from_secs(30);

/// The time between two looks at such an editor.
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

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
    let Some(editor) = look(&project)? else {
        return Err(EditorClientError::NoOpenEditor { project });
    };
    match client_of(&editor, &project) {
        Some(client) => Ok(client),
        None => Err(EditorClientError::EditorNotAnswering { project, editor }),
    }
}

/// Send the verb `api` to the editor that has `project` open, windowed or
/// headless, and answer with its response and the connection that brought it.
/// The answer is `None` when no editor has the project open.
///
/// An editor can start or close between the look for it and the request, so it
/// is looked for again while the request has not reached it or it takes no
/// work, but never once it may have taken a run.
pub async fn ask_open_editor(
    project: &Path,
    api: &str,
    arguments: serde_json::Value,
) -> Result<Option<(EditorClient, EditorHostResponse)>, EditorClientError> {
    let deadline = Instant::now() + SETTLE_WAIT;
    loop {
        let Some(mut client) = open_editor(project, deadline).await? else {
            return Ok(None);
        };
        let answer = client.invoke(api, arguments.clone()).await;
        let unsettled = match &answer {
            Ok(response) => refusal_of(response).is_some_and(|refusal| refusal.code == "session_retiring"),
            Err(error) => error.is_lost_connection(),
        };
        if !unsettled || Instant::now() >= deadline {
            return answer.map(|response| Some((client, response)));
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The editor that has `project` open, once it answers on a socket. A headless
/// one without a socket is starting or closing and is waited for; a windowed
/// one may never get a socket, so it is an error that names it.
async fn open_editor(project: &Path, deadline: Instant) -> Result<Option<EditorClient>, EditorClientError> {
    loop {
        let Some(editor) = look(project)? else {
            return Ok(None);
        };
        if let Some(client) = client_of(&editor, project) {
            return Ok(Some(client));
        }
        let is_windowed = matches!(
            editor.record,
            Some(EditorRecord {
                mode: HostMode::Live,
                ..
            })
        );
        if is_windowed || Instant::now() >= deadline {
            let project = project.to_path_buf();
            return Err(EditorClientError::EditorNotAnswering { project, editor });
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

fn look(project: &Path) -> Result<Option<OpenEditor>, EditorClientError> {
    find_editor(project).map_err(|source| EditorClientError::EditorLock {
        project: project.to_path_buf(),
        source,
    })
}

/// A client of `editor` that holds it to `project`, when its record names a socket.
fn client_of(editor: &OpenEditor, project: &Path) -> Option<EditorClient> {
    let endpoint = editor.record.as_ref()?.endpoint.as_ref()?;
    Some(EditorClient::targeted(
        endpoint.socket.clone(),
        Some(project.to_path_buf()),
    ))
}

#[cfg(test)]
#[path = "tests/target.rs"]
mod tests;
