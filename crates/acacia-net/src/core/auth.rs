//! Connection authentication hook.
//!
//! **`AuthHandler` is server-side only.** A client running `Net::connect`
//! never authorizes; it presents a token to the server which the server's
//! `AuthHandler::authorize` evaluates. The trait lives in `core/` because
//! the type definition itself is side-agnostic, but only `Net::listen`
//! reads it. On a client-only build the registered handler is unused.

use std::net::SocketAddr;

/// Opaque per-connection data attached on `AuthResult::Accept`. Game code
/// can read it back through `NetEvent::Connected` (Tentative; surface
/// shape decided in W4-W5 once a real game-side consumer exists).
#[derive(Debug, Clone, Default)]
pub struct ClientData {
    pub display_name: Option<String>,
    pub session_token: Option<Vec<u8>>,
}

/// Reason the auth handler rejected a connection.
#[derive(Debug, Clone)]
pub struct RejectReason(pub String);

impl RejectReason {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
}

/// Auth handler outcome.
pub enum AuthResult {
    Accept(ClientData),
    Reject(RejectReason),
}

/// Server-side connection authorizer.
///
/// Called once per incoming connection before the connection surfaces as
/// `NetEvent::Connected`. On `Accept`, the connection becomes visible to
/// game code; on `Reject` it is closed and `NetEvent::Error` is emitted on
/// the initiator side.
pub trait AuthHandler: Send + Sync + 'static {
    fn authorize(&self, addr: SocketAddr, token: &[u8]) -> AuthResult;
}

/// The default handler that accepts every connection.
pub struct AcceptAll;

impl AuthHandler for AcceptAll {
    fn authorize(&self, _addr: SocketAddr, _token: &[u8]) -> AuthResult {
        AuthResult::Accept(ClientData::default())
    }
}
