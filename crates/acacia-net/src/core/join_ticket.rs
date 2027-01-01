//! ACJT join-ticket verification.
//!
//! The ticket is a short-lived, server-audience-bound bearer credential. It
//! is deliberately fixed-format so the Rust transport and managed HTTP/
//! WebSocket surfaces share one byte-exact contract without JSON parsing or
//! reflection on the gameplay admission path.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use thiserror::Error;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::core::clock::{SystemTime, UNIX_EPOCH};

type HmacSha256 = Hmac<Sha256>;

mod issuer;
pub use issuer::{IssuedJoinTicket, JoinTicketIssueError, JoinTicketIssuer};

pub const JOIN_TICKET_MAGIC: u32 = 0x4143_4A54;
pub const JOIN_TICKET_VERSION: u8 = 0;
pub const JOIN_TICKET_KEY_BYTES: usize = 32;
pub const JOIN_TICKET_NONCE_BYTES: usize = 16;
pub const JOIN_TICKET_SUBJECT_BYTES: usize = 16;
pub const JOIN_TICKET_TAG_BYTES: usize = 32;
pub const JOIN_TICKET_PREFIX_BYTES: usize = 61;
pub const MIN_JOIN_TICKET_BYTES: usize = JOIN_TICKET_PREFIX_BYTES + JOIN_TICKET_TAG_BYTES;
pub const MAX_JOIN_TICKET_BYTES: usize = 4096;
pub const MAX_JOIN_TICKET_AUDIENCE_BYTES: usize = 128;
pub const MAX_JOIN_TICKET_CLAIMS_BYTES: usize = 2048;
pub const MAX_JOIN_TICKET_LIFETIME_SECONDS: u64 = 300;
pub const MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS: u64 = 30;
pub const MAX_JOIN_TICKET_REPLAY_CAPACITY: usize = 65_536;

pub const DEFAULT_JOIN_TICKET_CLOCK_SKEW_SECONDS: u64 = 5;
pub const DEFAULT_JOIN_TICKET_REPLAY_CAPACITY: usize = 4096;

const KEY_ID_OFFSET: usize = 5;
const ISSUED_AT_OFFSET: usize = 9;
const EXPIRES_AT_OFFSET: usize = 17;
const NONCE_OFFSET: usize = 25;
const SUBJECT_OFFSET: usize = 41;
const AUDIENCE_LENGTH_OFFSET: usize = 57;
const CLAIMS_LENGTH_OFFSET: usize = 59;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum JoinTicketConfigError {
    #[error("join-ticket signing key must be exactly {JOIN_TICKET_KEY_BYTES} bytes")]
    InvalidKeyLength,
    #[error("join-ticket audience must contain 1..={MAX_JOIN_TICKET_AUDIENCE_BYTES} bytes")]
    InvalidAudience,
    #[error("join-ticket clock skew exceeds {MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS} seconds")]
    ClockSkewTooLarge,
    #[error("join-ticket maximum lifetime must be in 1..={MAX_JOIN_TICKET_LIFETIME_SECONDS} seconds")]
    InvalidMaximumLifetime,
    #[error("join-ticket replay capacity must be in 1..={MAX_JOIN_TICKET_REPLAY_CAPACITY}")]
    InvalidReplayCapacity,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum JoinTicketValidationError {
    #[error("join ticket has an invalid length")]
    InvalidLength,
    #[error("join ticket has an unsupported header")]
    InvalidHeader,
    #[error("join ticket contains invalid bounded lengths")]
    InvalidFieldLength,
    #[error("join ticket signature or key id is invalid")]
    InvalidSignature,
    #[error("join ticket lifetime is invalid")]
    InvalidLifetime,
    #[error("join ticket is not currently valid")]
    OutsideValidityWindow,
    #[error("join ticket audience does not match this server")]
    WrongAudience,
    #[error("join ticket subject is empty")]
    EmptySubject,
    #[error("join ticket has already been redeemed")]
    Replay,
    #[error("join-ticket replay cache is full")]
    ReplayCapacity,
    #[error("system clock is before the Unix epoch")]
    InvalidSystemClock,
}

impl JoinTicketConfigError {
    pub(crate) fn into_net_error(self) -> crate::core::error::NetError {
        crate::core::error::NetError::AuthRejected(self.to_string())
    }
}

impl JoinTicketValidationError {
    pub(crate) fn into_net_error(self) -> crate::core::error::NetError {
        crate::core::error::NetError::AuthRejected(self.to_string())
    }
}

/// Fixed 32-byte HMAC key. Clones receive their own zeroizing allocation and
/// debug output never exposes the secret.
#[derive(Clone)]
pub struct JoinTicketSigningKey {
    key_id: u32,
    secret: Zeroizing<[u8; JOIN_TICKET_KEY_BYTES]>,
}

impl JoinTicketSigningKey {
    pub fn from_bytes(key_id: u32, secret: &[u8]) -> Result<Self, crate::core::error::NetError> {
        Self::from_bytes_detailed(key_id, secret).map_err(JoinTicketConfigError::into_net_error)
    }

    pub(crate) fn from_bytes_detailed(key_id: u32, secret: &[u8]) -> Result<Self, JoinTicketConfigError> {
        let secret: [u8; JOIN_TICKET_KEY_BYTES] =
            secret.try_into().map_err(|_| JoinTicketConfigError::InvalidKeyLength)?;
        Ok(Self {
            key_id,
            secret: Zeroizing::new(secret),
        })
    }

    pub fn key_id(&self) -> u32 {
        self.key_id
    }

    fn secret(&self) -> &[u8] {
        self.secret.as_ref()
    }
}

impl std::fmt::Debug for JoinTicketSigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinTicketSigningKey")
            .field("key_id", &self.key_id)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// Who a join ticket admits. The times have whole seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JoinTicketIdentity {
    pub subject: Uuid,
    pub issued_at: SystemTime,
    pub expires_at: SystemTime,
    pub claims: Vec<u8>,
}

/// The identity fields of a ticket in their wire form.
struct TicketFields {
    nonce: [u8; JOIN_TICKET_NONCE_BYTES],
    subject: [u8; JOIN_TICKET_SUBJECT_BYTES],
    issued_at: u64,
    expires_at: u64,
    claims: Vec<u8>,
}

impl TicketFields {
    fn into_identity(self) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
        Ok(JoinTicketIdentity {
            subject: Uuid::from_bytes(self.subject),
            issued_at: unix_time(self.issued_at).ok_or(JoinTicketValidationError::InvalidLifetime)?,
            expires_at: unix_time(self.expires_at).ok_or(JoinTicketValidationError::InvalidLifetime)?,
            claims: self.claims,
        })
    }
}

/// The time `seconds` after the Unix epoch, if the platform's clock has it.
fn unix_time(seconds: u64) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// What a [`JoinTicketAuthenticator`] accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JoinTicketValidationOptions {
    /// The audience a ticket has to be issued for, without the white space
    /// around it.
    pub audience: String,
    /// How far the issuer's clock may be from this one.
    pub clock_skew: Duration,
    /// The longest lifetime of an accepted ticket.
    pub max_lifetime: Duration,
    /// How many redeemed tickets are remembered until they expire.
    pub replay_capacity: usize,
}

impl JoinTicketValidationOptions {
    pub fn new(audience: impl Into<String>) -> Self {
        Self {
            audience: audience.into(),
            clock_skew: Duration::from_secs(DEFAULT_JOIN_TICKET_CLOCK_SKEW_SECONDS),
            max_lifetime: Duration::from_secs(MAX_JOIN_TICKET_LIFETIME_SECONDS),
            replay_capacity: DEFAULT_JOIN_TICKET_REPLAY_CAPACITY,
        }
    }

    #[must_use]
    pub fn with_clock_skew(mut self, clock_skew: Duration) -> Self {
        self.clock_skew = clock_skew;
        self
    }

    #[must_use]
    pub fn with_max_lifetime(mut self, max_lifetime: Duration) -> Self {
        self.max_lifetime = max_lifetime;
        self
    }

    #[must_use]
    pub fn with_replay_capacity(mut self, replay_capacity: usize) -> Self {
        self.replay_capacity = replay_capacity;
        self
    }

    fn validate(&self) -> Result<(), JoinTicketConfigError> {
        if self.clock_skew > Duration::from_secs(MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS) {
            return Err(JoinTicketConfigError::ClockSkewTooLarge);
        }
        if self.max_lifetime.is_zero() || self.max_lifetime > Duration::from_secs(MAX_JOIN_TICKET_LIFETIME_SECONDS) {
            return Err(JoinTicketConfigError::InvalidMaximumLifetime);
        }
        if self.replay_capacity == 0 || self.replay_capacity > MAX_JOIN_TICKET_REPLAY_CAPACITY {
            return Err(JoinTicketConfigError::InvalidReplayCapacity);
        }
        Ok(())
    }

    /// The clock skew in whole seconds, rounded up: the ticket wire carries
    /// whole seconds, and a fraction of a second widens the window.
    fn clock_skew_whole_seconds(&self) -> u64 {
        ceil_seconds(self.clock_skew)
    }

    /// The maximum lifetime in whole seconds, rounded up.
    fn max_lifetime_whole_seconds(&self) -> u64 {
        ceil_seconds(self.max_lifetime)
    }
}

/// `audience` without the white space around it.
fn checked_audience(audience: &str) -> Result<String, JoinTicketConfigError> {
    let audience = audience.trim();
    if audience.is_empty() || audience.len() > MAX_JOIN_TICKET_AUDIENCE_BYTES {
        return Err(JoinTicketConfigError::InvalidAudience);
    }
    Ok(audience.to_owned())
}

fn ceil_seconds(duration: Duration) -> u64 {
    duration.as_secs() + u64::from(duration.subsec_nanos() != 0)
}

/// Synchronous, allocation-bounded ACJT verifier with a fail-closed replay
/// cache. No network or storage I/O occurs in [`Self::try_validate`].
pub struct JoinTicketAuthenticator {
    key: JoinTicketSigningKey,
    options: JoinTicketValidationOptions,
    spent: Mutex<JoinTicketReplayCache>,
}

impl JoinTicketAuthenticator {
    pub fn new(
        key: JoinTicketSigningKey,
        options: JoinTicketValidationOptions,
    ) -> Result<Self, crate::core::error::NetError> {
        Self::new_detailed(key, options).map_err(JoinTicketConfigError::into_net_error)
    }

    pub(crate) fn new_detailed(
        key: JoinTicketSigningKey,
        mut options: JoinTicketValidationOptions,
    ) -> Result<Self, JoinTicketConfigError> {
        options.validate()?;
        options.audience = checked_audience(&options.audience)?;
        Ok(Self {
            key,
            spent: Mutex::new(JoinTicketReplayCache::new(options.replay_capacity)),
            options,
        })
    }

    pub fn audience(&self) -> &str {
        &self.options.audience
    }

    pub fn try_validate(&self, ticket: &[u8]) -> Result<JoinTicketIdentity, crate::core::error::NetError> {
        self.try_validate_detailed(ticket)
            .map_err(JoinTicketValidationError::into_net_error)
    }

    pub(crate) fn try_validate_detailed(&self, ticket: &[u8]) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| JoinTicketValidationError::InvalidSystemClock)?
            .as_secs();
        self.try_validate_at_detailed(ticket, now)
    }

    pub(crate) fn try_validate_at_detailed(
        &self,
        ticket: &[u8],
        now: u64,
    ) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
        let fields = verify_ticket(ticket, &self.key, &self.options, now)?;
        let oldest_accepted_expiration = now.saturating_sub(self.options.clock_skew_whole_seconds());
        let mut spent = self.spent.lock().unwrap_or_else(|error| error.into_inner());
        spent.try_spend(fields.nonce, fields.expires_at, oldest_accepted_expiration)?;
        drop(spent);
        fields.into_identity()
    }

    #[cfg(test)]
    fn replay_len(&self) -> usize {
        self.spent.lock().unwrap_or_else(|error| error.into_inner()).len()
    }
}

#[derive(Clone, Copy)]
struct JoinTicketReplayEntry {
    nonce: [u8; JOIN_TICKET_NONCE_BYTES],
    expires_at: u64,
}

struct JoinTicketReplayCache {
    capacity: usize,
    heap: Vec<JoinTicketReplayEntry>,
    indices: HashMap<[u8; JOIN_TICKET_NONCE_BYTES], usize>,
}

impl JoinTicketReplayCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            heap: Vec::with_capacity(capacity),
            indices: HashMap::with_capacity(capacity),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.heap.len()
    }

    fn try_spend(
        &mut self,
        nonce: [u8; JOIN_TICKET_NONCE_BYTES],
        expires_at: u64,
        oldest_accepted_expiration: u64,
    ) -> Result<(), JoinTicketValidationError> {
        if let Some(&index) = self.indices.get(&nonce) {
            if self.heap[index].expires_at >= oldest_accepted_expiration {
                return Err(JoinTicketValidationError::Replay);
            }
            self.remove(index);
        }

        if self.heap.len() == self.capacity {
            if self.heap[0].expires_at >= oldest_accepted_expiration {
                return Err(JoinTicketValidationError::ReplayCapacity);
            }
            self.remove(0);
        }

        let index = self.heap.len();
        self.heap.push(JoinTicketReplayEntry { nonce, expires_at });
        self.indices.insert(nonce, index);
        self.sift_up(index);
        Ok(())
    }

    fn remove(&mut self, index: usize) {
        let removed = self.heap.swap_remove(index);
        self.indices.remove(&removed.nonce);
        if index == self.heap.len() {
            return;
        }

        let moved = self.heap[index];
        self.indices.insert(moved.nonce, index);
        if index > 0 && Self::less(moved, self.heap[(index - 1) / 2]) {
            self.sift_up(index);
        } else {
            self.sift_down(index);
        }
    }

    fn sift_up(&mut self, mut index: usize) {
        while index > 0 {
            let parent = (index - 1) / 2;
            if !Self::less(self.heap[index], self.heap[parent]) {
                break;
            }
            self.heap.swap(index, parent);
            self.indices.insert(self.heap[index].nonce, index);
            self.indices.insert(self.heap[parent].nonce, parent);
            index = parent;
        }
    }

    fn sift_down(&mut self, mut index: usize) {
        let half = self.heap.len() / 2;
        while index < half {
            let left = (index * 2) + 1;
            let right = left + 1;
            let child = if right < self.heap.len() && Self::less(self.heap[right], self.heap[left]) {
                right
            } else {
                left
            };
            if !Self::less(self.heap[child], self.heap[index]) {
                break;
            }
            self.heap.swap(index, child);
            self.indices.insert(self.heap[index].nonce, index);
            self.indices.insert(self.heap[child].nonce, child);
            index = child;
        }
    }

    fn less(left: JoinTicketReplayEntry, right: JoinTicketReplayEntry) -> bool {
        (left.expires_at, left.nonce) < (right.expires_at, right.nonce)
    }
}

impl std::fmt::Debug for JoinTicketAuthenticator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinTicketAuthenticator")
            .field("key_id", &self.key.key_id())
            .field("audience", &self.options.audience)
            .field("replay_capacity", &self.options.replay_capacity)
            .field("key", &"<redacted>")
            .finish()
    }
}

fn verify_ticket(
    ticket: &[u8],
    key: &JoinTicketSigningKey,
    options: &JoinTicketValidationOptions,
    now: u64,
) -> Result<TicketFields, JoinTicketValidationError> {
    if !(MIN_JOIN_TICKET_BYTES..=MAX_JOIN_TICKET_BYTES).contains(&ticket.len()) {
        return Err(JoinTicketValidationError::InvalidLength);
    }
    if read_u32(ticket, 0) != Some(JOIN_TICKET_MAGIC) || ticket.get(4).copied() != Some(JOIN_TICKET_VERSION) {
        return Err(JoinTicketValidationError::InvalidHeader);
    }
    let audience_len =
        read_u16(ticket, AUDIENCE_LENGTH_OFFSET).ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    let claims_len =
        read_u16(ticket, CLAIMS_LENGTH_OFFSET).ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    if audience_len == 0 || audience_len > MAX_JOIN_TICKET_AUDIENCE_BYTES || claims_len > MAX_JOIN_TICKET_CLAIMS_BYTES {
        return Err(JoinTicketValidationError::InvalidFieldLength);
    }
    let unsigned_len = JOIN_TICKET_PREFIX_BYTES
        .checked_add(audience_len)
        .and_then(|length| length.checked_add(claims_len))
        .ok_or(JoinTicketValidationError::InvalidFieldLength)?;
    if unsigned_len
        .checked_add(JOIN_TICKET_TAG_BYTES)
        .filter(|length| *length == ticket.len())
        .is_none()
    {
        return Err(JoinTicketValidationError::InvalidFieldLength);
    }

    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(key.secret())
        .expect("ACJT signing keys always have a valid HMAC length");
    mac.update(&ticket[..unsigned_len]);
    if mac.verify_slice(&ticket[unsigned_len..]).is_err() || read_u32(ticket, KEY_ID_OFFSET) != Some(key.key_id()) {
        return Err(JoinTicketValidationError::InvalidSignature);
    }

    let issued_at = read_u64(ticket, ISSUED_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    let expires_at = read_u64(ticket, EXPIRES_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    if issued_at > i64::MAX as u64
        || expires_at > i64::MAX as u64
        || expires_at < issued_at
        || expires_at - issued_at > options.max_lifetime_whole_seconds()
    {
        return Err(JoinTicketValidationError::InvalidLifetime);
    }
    let clock_skew = options.clock_skew_whole_seconds();
    if issued_at > now.saturating_add(clock_skew) || expires_at < now.saturating_sub(clock_skew) {
        return Err(JoinTicketValidationError::OutsideValidityWindow);
    }

    let audience_start = JOIN_TICKET_PREFIX_BYTES;
    let audience_end = audience_start + audience_len;
    if &ticket[audience_start..audience_end] != options.audience.as_bytes() {
        return Err(JoinTicketValidationError::WrongAudience);
    }
    let subject: [u8; JOIN_TICKET_SUBJECT_BYTES] = ticket[SUBJECT_OFFSET..SUBJECT_OFFSET + JOIN_TICKET_SUBJECT_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete subject");
    if subject == [0; JOIN_TICKET_SUBJECT_BYTES] {
        return Err(JoinTicketValidationError::EmptySubject);
    }
    let nonce = ticket[NONCE_OFFSET..NONCE_OFFSET + JOIN_TICKET_NONCE_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete nonce");
    Ok(TicketFields {
        nonce,
        subject,
        issued_at,
        expires_at,
        claims: ticket[audience_end..audience_end + claims_len].to_vec(),
    })
}

/// Decode identity fields after an external authenticator has accepted the
/// exact ticket bytes. This deliberately does not repeat signature, audience,
/// clock, or replay validation; the accepting authenticator owns those checks.
/// It still validates the complete bounded ACJT envelope before any identity
/// becomes visible to gameplay.
#[cfg(feature = "script-bridge")]
#[cfg(any(feature = "quic", feature = "websocket"))]
pub(crate) fn decode_validated_ticket_identity(ticket: &[u8]) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
    if !(MIN_JOIN_TICKET_BYTES..=MAX_JOIN_TICKET_BYTES).contains(&ticket.len()) {
        return Err(JoinTicketValidationError::InvalidLength);
    }
    if read_u32(ticket, 0) != Some(JOIN_TICKET_MAGIC) || ticket.get(4).copied() != Some(JOIN_TICKET_VERSION) {
        return Err(JoinTicketValidationError::InvalidHeader);
    }

    let audience_len =
        read_u16(ticket, AUDIENCE_LENGTH_OFFSET).ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    let claims_len =
        read_u16(ticket, CLAIMS_LENGTH_OFFSET).ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    if audience_len == 0 || audience_len > MAX_JOIN_TICKET_AUDIENCE_BYTES || claims_len > MAX_JOIN_TICKET_CLAIMS_BYTES {
        return Err(JoinTicketValidationError::InvalidFieldLength);
    }
    let unsigned_len = JOIN_TICKET_PREFIX_BYTES
        .checked_add(audience_len)
        .and_then(|length| length.checked_add(claims_len))
        .ok_or(JoinTicketValidationError::InvalidFieldLength)?;
    if unsigned_len
        .checked_add(JOIN_TICKET_TAG_BYTES)
        .filter(|length| *length == ticket.len())
        .is_none()
    {
        return Err(JoinTicketValidationError::InvalidFieldLength);
    }

    let issued_at = read_u64(ticket, ISSUED_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    let expires_at = read_u64(ticket, EXPIRES_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    if issued_at > i64::MAX as u64 || expires_at > i64::MAX as u64 || expires_at < issued_at {
        return Err(JoinTicketValidationError::InvalidLifetime);
    }
    let subject: [u8; JOIN_TICKET_SUBJECT_BYTES] = ticket[SUBJECT_OFFSET..SUBJECT_OFFSET + JOIN_TICKET_SUBJECT_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete subject");
    if subject == [0; JOIN_TICKET_SUBJECT_BYTES] {
        return Err(JoinTicketValidationError::EmptySubject);
    }
    let nonce = ticket[NONCE_OFFSET..NONCE_OFFSET + JOIN_TICKET_NONCE_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete nonce");
    let claims_start = JOIN_TICKET_PREFIX_BYTES + audience_len;
    TicketFields {
        nonce,
        subject,
        issued_at,
        expires_at,
        claims: ticket[claims_start..claims_start + claims_len].to_vec(),
    }
    .into_identity()
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(offset..offset + 8)?.try_into().ok()?))
}

pub(crate) fn encode_ticket(
    key: &JoinTicketSigningKey,
    issued_at: u64,
    expires_at: u64,
    nonce: [u8; JOIN_TICKET_NONCE_BYTES],
    subject: [u8; JOIN_TICKET_SUBJECT_BYTES],
    audience: &[u8],
    claims: &[u8],
) -> Vec<u8> {
    let unsigned_len = JOIN_TICKET_PREFIX_BYTES + audience.len() + claims.len();
    let mut ticket = vec![0; unsigned_len + JOIN_TICKET_TAG_BYTES];
    ticket[0..4].copy_from_slice(&JOIN_TICKET_MAGIC.to_be_bytes());
    ticket[4] = JOIN_TICKET_VERSION;
    ticket[KEY_ID_OFFSET..KEY_ID_OFFSET + 4].copy_from_slice(&key.key_id().to_be_bytes());
    ticket[ISSUED_AT_OFFSET..ISSUED_AT_OFFSET + 8].copy_from_slice(&issued_at.to_be_bytes());
    ticket[EXPIRES_AT_OFFSET..EXPIRES_AT_OFFSET + 8].copy_from_slice(&expires_at.to_be_bytes());
    ticket[NONCE_OFFSET..NONCE_OFFSET + JOIN_TICKET_NONCE_BYTES].copy_from_slice(&nonce);
    ticket[SUBJECT_OFFSET..SUBJECT_OFFSET + JOIN_TICKET_SUBJECT_BYTES].copy_from_slice(&subject);
    ticket[AUDIENCE_LENGTH_OFFSET..AUDIENCE_LENGTH_OFFSET + 2].copy_from_slice(&(audience.len() as u16).to_be_bytes());
    ticket[CLAIMS_LENGTH_OFFSET..CLAIMS_LENGTH_OFFSET + 2].copy_from_slice(&(claims.len() as u16).to_be_bytes());
    ticket[JOIN_TICKET_PREFIX_BYTES..JOIN_TICKET_PREFIX_BYTES + audience.len()].copy_from_slice(audience);
    ticket[JOIN_TICKET_PREFIX_BYTES + audience.len()..unsigned_len].copy_from_slice(claims);
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(key.secret()).expect("signing key has a valid HMAC length");
    mac.update(&ticket[..unsigned_len]);
    ticket[unsigned_len..].copy_from_slice(&mac.finalize().into_bytes());
    ticket
}

#[cfg(test)]
#[path = "../tests/core/join_ticket/mod.rs"]
mod tests;
