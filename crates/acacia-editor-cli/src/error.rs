use std::path::PathBuf;
use std::process::ExitStatus;

#[derive(Debug, thiserror::Error)]
pub enum EditorCliError {
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error("{0}")]
    BuiltinManifest(#[source] Box<dyn std::error::Error + Send + Sync>),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Client(#[from] acacia_editor_client::EditorClientError),

    #[error(transparent)]
    Join(#[from] tokio::task::JoinError),

    #[error(transparent)]
    Play(#[from] acacia_editor::session::SessionPlayError),

    #[error(transparent)]
    Replay(#[from] acacia_editor::protocol::SessionReplayError),

    #[error("editor replay failed: {0}")]
    ReplayExecution(#[source] acacia_editor::protocol::SessionReplayError),

    #[error("invalid replay log: {0}")]
    InvalidReplayLog(#[source] acacia_editor::protocol::SessionReplayError),

    #[error("failed to read replay log {}: {source}", .path.display())]
    ReadReplayLog {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write replay log {}: {source}", .path.display())]
    WriteReplayLog {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("editor replay response mismatch")]
    ReplayResponseMismatch,

    #[error("failed to encode editor output: {0}")]
    EncodeOutput(#[source] serde_json::Error),

    #[error("editor {action} failed: {message}")]
    EditorActionFailed { action: String, message: String },

    #[error(transparent)]
    Extensions(#[from] acacia_editor_host::editor_services::ExtensionServiceError),

    #[error("{0}")]
    StartSession(#[source] acacia_editor_host::session_thread::SessionThreadError),

    #[error("{0}")]
    StopSession(#[source] acacia_editor_host::session_thread::SessionThreadError),

    #[error("Headless host stopped during startup")]
    StoppedDuringStartup,

    #[error("{}", acacia_editor_host::session_thread::SESSION_THREAD_CLOSED)]
    SessionThreadClosed,

    #[error("Host did not return an invocation: {0}")]
    InvalidInvocationResponse(#[source] serde_json::Error),

    #[error("Arguments exceed 16 MiB")]
    ArgumentsTooLarge,

    #[error("{0}")]
    RouteRejected(String),

    #[error("Multiple editor sessions match; specify --session or --socket")]
    MultipleMatchingSessions,

    #[error("Socket {} already exists; select it explicitly or choose a new path", .path.display())]
    SocketAlreadyExists { path: PathBuf },

    #[error("Headless host exited {status}: {stderr}\nThe full log is {}", .log.display())]
    HostExitedDuringStartup {
        status: ExitStatus,
        stderr: String,
        log: PathBuf,
    },

    #[error("Another host owns the requested socket")]
    SocketOwnedByAnotherHost,

    #[error("{0}")]
    InvalidUsage(&'static str),
}
