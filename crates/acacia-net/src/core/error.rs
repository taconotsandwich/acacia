//! Error types for the networking core.

use thiserror::Error;

/// Errors emitted by the public networking surface.
///
/// The `Backpressure` variant is a Stable-tier invariant (the design notes
/// Stable Tier list): callers receive it when a bounded outbound queue is
/// full so they can choose drop / retry / escalate, never blocking on the
/// hot path.
#[derive(Debug, Error)]
pub enum NetError {
    #[error("io error: {0}")]
    Io(String),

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

    #[error("frame too large: {0} bytes exceeds MAX_FRAME_BYTES")]
    FrameTooLarge(usize),

    #[error("not implemented: {0}")]
    NotImplemented(&'static str),
}

/// Reason a connection terminated. Surfaced via `NetEvent::Disconnected`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    /// Local side closed the connection cleanly via `Net::disconnect`.
    LocalClose,
    /// Remote side closed cleanly.
    RemoteClose,
    /// Connection was lost (timeout, transport error, etc).
    Lost(String),
    /// Auth handler rejected the connection.
    AuthRejected(String),
}
