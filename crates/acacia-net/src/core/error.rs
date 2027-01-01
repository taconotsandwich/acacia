//! Error types for the networking core.

use thiserror::Error;

/// Errors emitted by the public networking surface.
///
/// Callers receive the `Backpressure` variant when a bounded outbound queue
/// is full so they can choose drop / retry / escalate, never blocking on the
/// hot path.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum NetError {
    #[error("io error: {0}")]
    IO(String),

    #[error("codec error: {0}")]
    Codec(String),

    #[error("backpressure: outbound queue full")]
    Backpressure,

    #[error("not connected")]
    NotConnected,

    #[error("conflict: type already registered with a different channel kind")]
    Conflict,

    #[error("transport error: {0}")]
    Transport(String),

    #[error("auth rejected: {0}")]
    AuthRejected(String),

    #[error("frame too large: {0} bytes exceeds MAX_APPLICATION_PAYLOAD_BYTES")]
    FrameTooLarge(usize),
}

/// The error for a launch value that does not have the form its key takes. It
/// names the key and the form, never the value: a launch value can be a secret.
pub(crate) fn needs(key: &str, form: &str) -> NetError {
    NetError::Transport(format!("launch key `{key}` needs {form}"))
}

/// Reason a connection terminated. Surfaced via `NetEvent::Disconnected`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisconnectReason {
    /// Local side closed the connection cleanly via `NetSession::disconnect`.
    LocalClose,
    /// Remote side closed cleanly.
    RemoteClose,
    /// Connection was lost (timeout, transport error, etc).
    Lost(String),
    /// Auth handler rejected the connection.
    AuthRejected(String),
}
