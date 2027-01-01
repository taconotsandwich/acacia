use super::*;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::core::auth::NetworkCredentials;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum JoinTicketIssueError {
    #[error("join-ticket subject must not be empty")]
    EmptySubject,
    #[error("join-ticket lifetime must be positive and at most {MAX_JOIN_TICKET_LIFETIME_SECONDS} seconds")]
    InvalidLifetime,
    #[error("join-ticket claims exceed {MAX_JOIN_TICKET_CLAIMS_BYTES} bytes")]
    ClaimsTooLarge,
    #[error("system clock cannot represent the ticket validity window")]
    InvalidSystemClock,
}

impl JoinTicketIssueError {
    pub(crate) fn into_net_error(self) -> crate::core::error::NetError {
        crate::core::error::NetError::AuthRejected(self.to_string())
    }
}

#[derive(Clone, Debug)]
pub struct JoinTicketIssuer {
    key: JoinTicketSigningKey,
    audience: String,
}

impl JoinTicketIssuer {
    pub fn new(key: JoinTicketSigningKey, audience: impl AsRef<str>) -> Result<Self, crate::core::error::NetError> {
        Self::new_detailed(key, audience).map_err(JoinTicketConfigError::into_net_error)
    }

    pub(crate) fn new_detailed(
        key: JoinTicketSigningKey,
        audience: impl AsRef<str>,
    ) -> Result<Self, JoinTicketConfigError> {
        Ok(Self {
            key,
            audience: checked_audience(audience.as_ref())?,
        })
    }

    pub fn audience(&self) -> &str {
        &self.audience
    }

    /// A ticket that admits `subject` once, from now until `lifetime` has
    /// passed, and hands the server `claims`.
    pub fn issue(
        &self,
        subject: Uuid,
        lifetime: Duration,
        claims: &[u8],
    ) -> Result<IssuedJoinTicket, crate::core::error::NetError> {
        self.issue_detailed(subject.into_bytes(), lifetime, claims)
            .map_err(JoinTicketIssueError::into_net_error)
    }

    pub(crate) fn issue_detailed(
        &self,
        subject: [u8; JOIN_TICKET_SUBJECT_BYTES],
        lifetime: Duration,
        claims: &[u8],
    ) -> Result<IssuedJoinTicket, JoinTicketIssueError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| JoinTicketIssueError::InvalidSystemClock)?
            .as_secs();
        self.issue_at(subject, lifetime, claims, now, Uuid::new_v4().into_bytes())
    }

    pub(super) fn issue_at(
        &self,
        subject: [u8; JOIN_TICKET_SUBJECT_BYTES],
        lifetime: Duration,
        claims: &[u8],
        issued_at: u64,
        nonce: [u8; JOIN_TICKET_NONCE_BYTES],
    ) -> Result<IssuedJoinTicket, JoinTicketIssueError> {
        if subject == [0; JOIN_TICKET_SUBJECT_BYTES] {
            return Err(JoinTicketIssueError::EmptySubject);
        }
        if lifetime.is_zero() || lifetime > Duration::from_secs(MAX_JOIN_TICKET_LIFETIME_SECONDS) {
            return Err(JoinTicketIssueError::InvalidLifetime);
        }
        if claims.len() > MAX_JOIN_TICKET_CLAIMS_BYTES {
            return Err(JoinTicketIssueError::ClaimsTooLarge);
        }
        let seconds = lifetime.as_secs() + u64::from(lifetime.subsec_nanos() != 0);
        let expires_at = issued_at
            .checked_add(seconds)
            .ok_or(JoinTicketIssueError::InvalidSystemClock)?;
        let expires = unix_time(expires_at).ok_or(JoinTicketIssueError::InvalidSystemClock)?;
        let audience = self.audience.as_bytes();
        let bytes = encode_ticket(&self.key, issued_at, expires_at, nonce, subject, audience, claims);
        Ok(IssuedJoinTicket {
            bytes: Zeroizing::new(bytes),
            subject: Uuid::from_bytes(subject),
            audience: self.audience.clone(),
            expires_at: expires,
        })
    }
}

/// A ticket for one client. Its bytes admit whoever presents them first, so
/// they leave it only as credentials or as text to send to that client.
#[derive(Clone)]
pub struct IssuedJoinTicket {
    bytes: Zeroizing<Vec<u8>>,
    subject: Uuid,
    audience: String,
    expires_at: SystemTime,
}

impl IssuedJoinTicket {
    #[cfg(test)]
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn subject(&self) -> Uuid {
        self.subject
    }

    pub fn audience(&self) -> &str {
        &self.audience
    }

    pub fn expires_at(&self) -> SystemTime {
        self.expires_at
    }

    pub fn create_credentials(&self) -> NetworkCredentials {
        NetworkCredentials::join_ticket(self.bytes.to_vec()).expect("issued ticket has validated lengths")
    }

    /// The ticket in base64url without padding, which
    /// [`NetworkCredentials::join_ticket_base64_url`] reads.
    pub fn export_base64_url(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.bytes.as_slice())
    }
}

impl std::fmt::Debug for IssuedJoinTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedJoinTicket")
            .field("subject", &self.subject)
            .field("audience", &self.audience)
            .field("expires_at", &self.expires_at)
            .field("bytes", &"<redacted>")
            .finish()
    }
}
