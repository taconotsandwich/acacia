use std::fmt;
use std::path::PathBuf;

use crate::HostMode;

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
    WrongHostMode {
        expected: HostMode,
        actual: String,
    },
    SessionIdMismatch,
    SessionHasNoProject,
    DifferentProjectOpen,
    MissingTargetSelector,
    NoMatchingSession {
        mode: HostMode,
    },
    MultipleMatchingSessions,
    ReadSessionsDir {
        path: PathBuf,
        source: std::io::Error,
    },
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
            Self::WrongHostMode { expected, actual } => {
                write!(f, "Expected a {} host; endpoint reports {actual:?}", expected.as_str())
            }
            Self::SessionIdMismatch => write!(
                f,
                "The selected editor session changed; select its new identity explicitly"
            ),
            Self::SessionHasNoProject => write!(f, "The selected session has no open project"),
            Self::DifferentProjectOpen => write!(f, "The selected editor session has a different project open"),
            Self::MissingTargetSelector => write!(f, "Select an editor with --project or --socket"),
            Self::NoMatchingSession { mode } => {
                let hint = match mode {
                    HostMode::Live => "Open this project in the editor, or select its --socket explicitly",
                    HostMode::Headless => "Start one with acacia editor headless --project <path> run session.start",
                };
                write!(f, "No matching {} editor session is running. {hint}", mode.as_str())
            }
            Self::MultipleMatchingSessions => {
                write!(f, "Multiple editor sessions match; specify --session or --socket")
            }
            Self::ReadSessionsDir { path, source } => write!(f, "{}: {source}", path.display()),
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
            | Self::ReadSessionsDir { source, .. } => Some(source),
            Self::UncertainMutation { source, .. } => Some(source),
            _ => None,
        }
    }
}
