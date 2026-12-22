use std::fmt;
use std::path::PathBuf;

use acacia_editor_protocol::editor_lock::OpenEditor;

/// Failure communicating with, validating, or discovering an editor control socket.
#[derive(Debug)]
pub enum EditorClientError {
    Json(serde_json::Error),
    MissingSessionIdentity,
    SessionChanged,
    ObserveWaitTooLong {
        wait_ms: u64,
        max_wait_ms: u64,
    },
    UnverifiedTargetedSession,
    CanonicalizePath {
        path: PathBuf,
        source: std::io::Error,
    },
    RequestTooLarge {
        bytes: usize,
        max_bytes: usize,
    },
    Connect {
        socket: PathBuf,
        source: std::io::Error,
    },
    PeerCred {
        socket: PathBuf,
        source: std::io::Error,
    },
    DifferentUser {
        socket: PathBuf,
        uid: u32,
    },
    UncertainMutation {
        api: String,
        source: Box<EditorClientError>,
    },
    UnsupportedSocketVerb {
        api: String,
    },
    Write(std::io::Error),
    Read(std::io::Error),
    NoRequestBytesAccepted,
    ConnectionClosed,
    OversizedOrIncompleteResponse,
    InvalidResponseJson(serde_json::Error),
    SessionHasNoProject,
    DifferentProjectOpen,
    MissingTargetSelector,
    /// Nothing holds the lock of `project`.
    NoOpenEditor {
        project: PathBuf,
    },
    /// `editor` has `project` open and names no socket it answers on.
    EditorNotAnswering {
        project: PathBuf,
        editor: OpenEditor,
    },
    EditorLock {
        project: PathBuf,
        source: std::io::Error,
    },
}

impl EditorClientError {
    /// Whether the process behind the socket was gone, or went, before it
    /// answered. An edit it may have taken is an uncertain mutation instead.
    pub fn is_lost_connection(&self) -> bool {
        matches!(
            self,
            Self::Connect { .. }
                | Self::Write(_)
                | Self::Read(_)
                | Self::NoRequestBytesAccepted
                | Self::ConnectionClosed
        )
    }
}

impl fmt::Display for EditorClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(source) => write!(f, "{source}"),
            Self::MissingSessionIdentity => write!(f, "Host returned no session identity"),
            Self::SessionChanged => write!(
                f,
                "The selected editor session changed; reconnect explicitly before issuing more operations"
            ),
            Self::ObserveWaitTooLong { max_wait_ms, .. } => write!(f, "waitMs must be at most {max_wait_ms}"),
            Self::UnverifiedTargetedSession => {
                write!(f, "Verify the editor session before sending a targeted request")
            }
            Self::CanonicalizePath { path, source } => write!(f, "{}: {source}", path.display()),
            Self::RequestTooLarge { .. } => write!(f, "Editor request exceeds 16 MiB"),
            Self::Connect { socket, source } => {
                write!(
                    f,
                    "cannot connect to editor control socket {}: {source}",
                    socket.display()
                )
            }
            Self::PeerCred { socket, source } => {
                write!(f, "cannot identify the process serving {}: {source}", socket.display())
            }
            Self::DifferentUser { socket, uid } => write!(
                f,
                "editor control socket {} is served by another user (uid {uid}); no request was sent",
                socket.display()
            ),
            Self::UncertainMutation { api, source } => {
                write!(
                    f,
                    "{source}; execution of '{api}' is uncertain; request was not replayed"
                )
            }
            Self::UnsupportedSocketVerb { api } => write!(
                f,
                "'{api}' is not accepted on the editor socket; call it through '{}'",
                acacia_editor_protocol::routes::api::AGENTIC_RUN
            ),
            Self::Write(source) | Self::Read(source) => write!(f, "{source}"),
            Self::NoRequestBytesAccepted => write!(f, "editor accepted no request bytes"),
            Self::ConnectionClosed => write!(f, "editor closed the control connection"),
            Self::OversizedOrIncompleteResponse => write!(f, "Editor response is oversized or incomplete"),
            Self::InvalidResponseJson(source) => write!(f, "invalid response JSON from editor: {source}"),
            Self::SessionHasNoProject => write!(f, "The selected session has no open project"),
            Self::DifferentProjectOpen => write!(f, "The selected editor session has a different project open"),
            Self::MissingTargetSelector => write!(f, "Select an editor with --project or --socket"),
            Self::NoOpenEditor { project } => write!(
                f,
                "No editor has project '{}' open. Open it in the editor, or start one with {}",
                project.display(),
                acacia_editor_protocol::routes::api::LAUNCHER_EDITOR_START
            ),
            Self::EditorNotAnswering { project, editor } => write!(
                f,
                "Project '{}' is open in {editor}, which has no control socket to answer on",
                project.display()
            ),
            Self::EditorLock { project, source } => {
                write!(
                    f,
                    "cannot tell whether an editor has {} open: {source}",
                    project.display()
                )
            }
        }
    }
}

impl std::error::Error for EditorClientError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(source) | Self::InvalidResponseJson(source) => Some(source),
            Self::CanonicalizePath { source, .. }
            | Self::Connect { source, .. }
            | Self::PeerCred { source, .. }
            | Self::Write(source)
            | Self::Read(source)
            | Self::EditorLock { source, .. } => Some(source),
            Self::UncertainMutation { source, .. } => Some(source),
            _ => None,
        }
    }
}
