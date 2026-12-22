use std::path::PathBuf;

use acacia_editor_protocol::editor_lock::OpenEditor;

/// Failure communicating with, validating, or discovering an editor control socket.
#[derive(Debug, thiserror::Error)]
pub enum EditorClientError {
    #[error("{0}")]
    Json(#[source] serde_json::Error),
    #[error("Host returned no session identity")]
    MissingSessionIdentity,
    #[error("The selected editor session changed; reconnect explicitly before issuing more operations")]
    SessionChanged,
    #[error("waitMs must be at most {max_wait_ms}")]
    ObserveWaitTooLong { wait_ms: u64, max_wait_ms: u64 },
    #[error("Verify the editor session before sending a targeted request")]
    UnverifiedTargetedSession,
    #[error("{}: {source}", .path.display())]
    CanonicalizePath {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Editor request exceeds 16 MiB")]
    RequestTooLarge { bytes: usize, max_bytes: usize },
    #[error("cannot connect to editor control socket {}: {source}", .socket.display())]
    Connect {
        socket: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot identify the process serving {}: {source}", .socket.display())]
    PeerCred {
        socket: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "editor control socket {} is served by another user (uid {uid}); no request was sent",
        .socket.display()
    )]
    DifferentUser { socket: PathBuf, uid: u32 },
    #[error("{source}; execution of '{api}' is uncertain; request was not replayed")]
    UncertainMutation {
        api: String,
        #[source]
        source: Box<EditorClientError>,
    },
    #[error(
        "'{api}' is not accepted on the editor socket; call it through '{}'",
        acacia_editor_protocol::routes::api::AGENTIC_RUN
    )]
    UnsupportedSocketVerb { api: String },
    #[error("{0}")]
    Write(#[source] std::io::Error),
    #[error("{0}")]
    Read(#[source] std::io::Error),
    #[error("editor accepted no request bytes")]
    NoRequestBytesAccepted,
    #[error("editor closed the control connection")]
    ConnectionClosed,
    #[error("Editor response is oversized or incomplete")]
    OversizedOrIncompleteResponse,
    #[error("invalid response JSON from editor: {0}")]
    InvalidResponseJson(#[source] serde_json::Error),
    #[error("The selected session has no open project")]
    SessionHasNoProject,
    #[error("The selected editor session has a different project open")]
    DifferentProjectOpen,
    #[error("Select an editor with --project or --socket")]
    MissingTargetSelector,
    /// Nothing holds the lock of `project`.
    #[error(
        "No editor has project '{}' open. Open it in the editor, or start one with {}",
        .project.display(),
        acacia_editor_protocol::routes::api::LAUNCHER_EDITOR_START
    )]
    NoOpenEditor { project: PathBuf },
    /// `editor` has `project` open and names no socket it answers on.
    #[error("Project '{}' is open in {editor}, which has no control socket to answer on", .project.display())]
    EditorNotAnswering { project: PathBuf, editor: OpenEditor },
    #[error("cannot tell whether an editor has {} open: {source}", .project.display())]
    EditorLock {
        project: PathBuf,
        #[source]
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
