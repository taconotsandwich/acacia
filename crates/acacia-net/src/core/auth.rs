//! Connection authentication hook.
//!
//! **`AuthHandler` is server-side only.** A client never authorizes; it
//! presents a token to the server, which the server's `AuthHandler::authorize`
//! evaluates. The trait lives in `core/` because the type definition itself is
//! side-agnostic, but only `NetSession::start_server` and
//! `NetSession::start_host` read it. On a client-only build the registered handler is unused.

use std::net::SocketAddr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::core::join_ticket::{
    JoinTicketAuthenticator, JoinTicketIdentity, MAX_JOIN_TICKET_BYTES, MIN_JOIN_TICKET_BYTES,
};

/// The only credential kind accepted by the ACJT admission protocol.
pub const JOIN_TICKET_CREDENTIAL_KIND: u8 = 1;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NetworkCredentialsError {
    #[error("join ticket must contain {MIN_JOIN_TICKET_BYTES}..={MAX_JOIN_TICKET_BYTES} bytes")]
    InvalidJoinTicketLength,
}

impl NetworkCredentialsError {
    pub(crate) fn into_net_error(self) -> crate::core::error::NetError {
        crate::core::error::NetError::AuthRejected(self.to_string())
    }
}

/// Owned client admission credential. The byte allocation is wiped on drop
/// and its debug representation is permanently redacted.
#[derive(Clone)]
pub struct NetworkCredentials {
    join_ticket: Zeroizing<Vec<u8>>,
}

impl NetworkCredentials {
    pub fn join_ticket(ticket: impl Into<Vec<u8>>) -> Result<Self, crate::core::error::NetError> {
        Self::join_ticket_detailed(ticket).map_err(NetworkCredentialsError::into_net_error)
    }

    /// Credentials from the text of a ticket, in base64url without padding, as
    /// [`crate::IssuedJoinTicket::export_base64_url`] gives it.
    pub fn join_ticket_base64_url(ticket: &str) -> Result<Self, crate::core::error::NetError> {
        // The text may be a secret, so the error does not repeat it.
        URL_SAFE_NO_PAD
            .decode(ticket)
            .map_err(|_| {
                crate::core::error::NetError::AuthRejected("a join ticket is base64url without padding".into())
            })
            .and_then(Self::join_ticket)
    }

    pub(crate) fn join_ticket_detailed(ticket: impl Into<Vec<u8>>) -> Result<Self, NetworkCredentialsError> {
        let ticket = Zeroizing::new(ticket.into());
        if !(MIN_JOIN_TICKET_BYTES..=MAX_JOIN_TICKET_BYTES).contains(&ticket.len()) {
            return Err(NetworkCredentialsError::InvalidJoinTicketLength);
        }
        Ok(Self { join_ticket: ticket })
    }

    #[cfg_attr(
        not(any(feature = "quic", test)),
        expect(dead_code, reason = "only the QUIC client presents its credentials")
    )]
    pub(crate) fn as_join_ticket(&self) -> &[u8] {
        self.join_ticket.as_slice()
    }
}

impl std::fmt::Debug for NetworkCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NetworkCredentials(JoinTicket, <redacted>)")
    }
}

/// Validated identity metadata produced by server admission. Transport code
/// never derives this data from a client-selected connection identifier.
#[derive(Debug, Clone, Default)]
pub struct ClientData {
    pub join_ticket: Option<JoinTicketIdentity>,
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

impl AuthHandler for JoinTicketAuthenticator {
    fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> AuthResult {
        match self.try_validate(token) {
            Ok(identity) => AuthResult::Accept(ClientData {
                join_ticket: Some(identity),
            }),
            Err(_) => AuthResult::Reject(RejectReason::new("invalid join ticket")),
        }
    }
}
