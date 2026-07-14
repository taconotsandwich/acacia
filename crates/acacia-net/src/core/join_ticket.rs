//! ACJT v1 join-ticket verification.
//!
//! The ticket is a short-lived, server-audience-bound bearer credential. It
//! is deliberately fixed-format so the Rust transport and managed HTTP/
//! WebSocket surfaces share one byte-exact contract without JSON parsing or
//! reflection on the gameplay admission path.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use thiserror::Error;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

pub const JOIN_TICKET_MAGIC: u32 = 0x4143_4A54;
pub const JOIN_TICKET_VERSION: u8 = 1;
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
    #[error(
        "join-ticket maximum lifetime must be in 1..={MAX_JOIN_TICKET_LIFETIME_SECONDS} seconds"
    )]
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

/// Fixed 32-byte HMAC key. Clones receive their own zeroizing allocation and
/// debug output never exposes the secret.
#[derive(Clone)]
pub struct JoinTicketSigningKey {
    key_id: u32,
    secret: Zeroizing<[u8; JOIN_TICKET_KEY_BYTES]>,
}

impl JoinTicketSigningKey {
    pub fn from_bytes(key_id: u32, secret: &[u8]) -> Result<Self, JoinTicketConfigError> {
        let secret: [u8; JOIN_TICKET_KEY_BYTES] = secret
            .try_into()
            .map_err(|_| JoinTicketConfigError::InvalidKeyLength)?;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinTicketIdentity {
    pub nonce: [u8; JOIN_TICKET_NONCE_BYTES],
    pub subject: [u8; JOIN_TICKET_SUBJECT_BYTES],
    pub issued_at: u64,
    pub expires_at: u64,
    pub claims: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinTicketValidationOptions {
    pub audience: Vec<u8>,
    pub clock_skew_seconds: u64,
    pub max_lifetime_seconds: u64,
    pub replay_capacity: usize,
}

impl JoinTicketValidationOptions {
    pub fn new(audience: impl Into<Vec<u8>>) -> Self {
        Self {
            audience: audience.into(),
            clock_skew_seconds: DEFAULT_JOIN_TICKET_CLOCK_SKEW_SECONDS,
            max_lifetime_seconds: MAX_JOIN_TICKET_LIFETIME_SECONDS,
            replay_capacity: DEFAULT_JOIN_TICKET_REPLAY_CAPACITY,
        }
    }

    fn validate(&self) -> Result<(), JoinTicketConfigError> {
        let audience = std::str::from_utf8(&self.audience)
            .map_err(|_| JoinTicketConfigError::InvalidAudience)?;
        if self.audience.is_empty()
            || self.audience.len() > MAX_JOIN_TICKET_AUDIENCE_BYTES
            || audience.trim().is_empty()
            || audience.trim() != audience
        {
            return Err(JoinTicketConfigError::InvalidAudience);
        }
        if self.clock_skew_seconds > MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS {
            return Err(JoinTicketConfigError::ClockSkewTooLarge);
        }
        if self.max_lifetime_seconds == 0
            || self.max_lifetime_seconds > MAX_JOIN_TICKET_LIFETIME_SECONDS
        {
            return Err(JoinTicketConfigError::InvalidMaximumLifetime);
        }
        if self.replay_capacity == 0 || self.replay_capacity > MAX_JOIN_TICKET_REPLAY_CAPACITY {
            return Err(JoinTicketConfigError::InvalidReplayCapacity);
        }
        Ok(())
    }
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
    ) -> Result<Self, JoinTicketConfigError> {
        options.validate()?;
        Ok(Self {
            key,
            spent: Mutex::new(JoinTicketReplayCache::new(options.replay_capacity)),
            options,
        })
    }

    pub fn audience(&self) -> &[u8] {
        &self.options.audience
    }

    pub fn try_validate(
        &self,
        ticket: &[u8],
    ) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| JoinTicketValidationError::InvalidSystemClock)?
            .as_secs();
        self.try_validate_at(ticket, now)
    }

    pub fn try_validate_at(
        &self,
        ticket: &[u8],
        now: u64,
    ) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
        let identity = verify_ticket(ticket, &self.key, &self.options, now)?;
        let oldest_accepted_expiration = now.saturating_sub(self.options.clock_skew_seconds);
        let mut spent = self.spent.lock().unwrap_or_else(|error| error.into_inner());
        spent.try_spend(
            identity.nonce,
            identity.expires_at,
            oldest_accepted_expiration,
        )?;
        Ok(identity)
    }

    #[cfg(test)]
    fn replay_len(&self) -> usize {
        self.spent
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .len()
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
            let child = if right < self.heap.len() && Self::less(self.heap[right], self.heap[left])
            {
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
            .field("audience", &String::from_utf8_lossy(&self.options.audience))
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
) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
    if !(MIN_JOIN_TICKET_BYTES..=MAX_JOIN_TICKET_BYTES).contains(&ticket.len()) {
        return Err(JoinTicketValidationError::InvalidLength);
    }
    if read_u32(ticket, 0) != Some(JOIN_TICKET_MAGIC)
        || ticket.get(4).copied() != Some(JOIN_TICKET_VERSION)
    {
        return Err(JoinTicketValidationError::InvalidHeader);
    }
    let audience_len = read_u16(ticket, AUDIENCE_LENGTH_OFFSET)
        .ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    let claims_len = read_u16(ticket, CLAIMS_LENGTH_OFFSET)
        .ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    if audience_len == 0
        || audience_len > MAX_JOIN_TICKET_AUDIENCE_BYTES
        || claims_len > MAX_JOIN_TICKET_CLAIMS_BYTES
    {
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
    if mac.verify_slice(&ticket[unsigned_len..]).is_err()
        || read_u32(ticket, KEY_ID_OFFSET) != Some(key.key_id())
    {
        return Err(JoinTicketValidationError::InvalidSignature);
    }

    let issued_at =
        read_u64(ticket, ISSUED_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    let expires_at =
        read_u64(ticket, EXPIRES_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    if issued_at > i64::MAX as u64
        || expires_at > i64::MAX as u64
        || expires_at < issued_at
        || expires_at - issued_at > options.max_lifetime_seconds
    {
        return Err(JoinTicketValidationError::InvalidLifetime);
    }
    if issued_at > now.saturating_add(options.clock_skew_seconds)
        || expires_at < now.saturating_sub(options.clock_skew_seconds)
    {
        return Err(JoinTicketValidationError::OutsideValidityWindow);
    }

    let audience_start = JOIN_TICKET_PREFIX_BYTES;
    let audience_end = audience_start + audience_len;
    if ticket[audience_start..audience_end] != options.audience {
        return Err(JoinTicketValidationError::WrongAudience);
    }
    let subject: [u8; JOIN_TICKET_SUBJECT_BYTES] = ticket
        [SUBJECT_OFFSET..SUBJECT_OFFSET + JOIN_TICKET_SUBJECT_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete subject");
    if subject == [0; JOIN_TICKET_SUBJECT_BYTES] {
        return Err(JoinTicketValidationError::EmptySubject);
    }
    let nonce = ticket[NONCE_OFFSET..NONCE_OFFSET + JOIN_TICKET_NONCE_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete nonce");
    Ok(JoinTicketIdentity {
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
#[cfg(feature = "ffi")]
#[cfg(feature = "quic")]
pub(crate) fn decode_validated_ticket_identity(
    ticket: &[u8],
) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
    if !(MIN_JOIN_TICKET_BYTES..=MAX_JOIN_TICKET_BYTES).contains(&ticket.len()) {
        return Err(JoinTicketValidationError::InvalidLength);
    }
    if read_u32(ticket, 0) != Some(JOIN_TICKET_MAGIC)
        || ticket.get(4).copied() != Some(JOIN_TICKET_VERSION)
    {
        return Err(JoinTicketValidationError::InvalidHeader);
    }

    let audience_len = read_u16(ticket, AUDIENCE_LENGTH_OFFSET)
        .ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    let claims_len = read_u16(ticket, CLAIMS_LENGTH_OFFSET)
        .ok_or(JoinTicketValidationError::InvalidFieldLength)? as usize;
    if audience_len == 0
        || audience_len > MAX_JOIN_TICKET_AUDIENCE_BYTES
        || claims_len > MAX_JOIN_TICKET_CLAIMS_BYTES
    {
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

    let issued_at =
        read_u64(ticket, ISSUED_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    let expires_at =
        read_u64(ticket, EXPIRES_AT_OFFSET).ok_or(JoinTicketValidationError::InvalidLifetime)?;
    if issued_at > i64::MAX as u64 || expires_at > i64::MAX as u64 || expires_at < issued_at {
        return Err(JoinTicketValidationError::InvalidLifetime);
    }
    let subject: [u8; JOIN_TICKET_SUBJECT_BYTES] = ticket
        [SUBJECT_OFFSET..SUBJECT_OFFSET + JOIN_TICKET_SUBJECT_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete subject");
    if subject == [0; JOIN_TICKET_SUBJECT_BYTES] {
        return Err(JoinTicketValidationError::EmptySubject);
    }
    let nonce = ticket[NONCE_OFFSET..NONCE_OFFSET + JOIN_TICKET_NONCE_BYTES]
        .try_into()
        .expect("ACJT fixed prefix includes the complete nonce");
    let claims_start = JOIN_TICKET_PREFIX_BYTES + audience_len;
    Ok(JoinTicketIdentity {
        nonce,
        subject,
        issued_at,
        expires_at,
        claims: ticket[claims_start..claims_start + claims_len].to_vec(),
    })
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        bytes.get(offset..offset + 8)?.try_into().ok()?,
    ))
}

#[cfg(test)]
pub(crate) fn sign_test_ticket(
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
    ticket[AUDIENCE_LENGTH_OFFSET..AUDIENCE_LENGTH_OFFSET + 2]
        .copy_from_slice(&(audience.len() as u16).to_be_bytes());
    ticket[CLAIMS_LENGTH_OFFSET..CLAIMS_LENGTH_OFFSET + 2]
        .copy_from_slice(&(claims.len() as u16).to_be_bytes());
    ticket[JOIN_TICKET_PREFIX_BYTES..JOIN_TICKET_PREFIX_BYTES + audience.len()]
        .copy_from_slice(audience);
    ticket[JOIN_TICKET_PREFIX_BYTES + audience.len()..unsigned_len].copy_from_slice(claims);
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(key.secret())
        .expect("test signing key has a valid HMAC length");
    mac.update(&ticket[..unsigned_len]);
    ticket[unsigned_len..].copy_from_slice(&mac.finalize().into_bytes());
    ticket
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_700_000_000;
    const SUBJECT: [u8; 16] = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE,
        0xFF,
    ];

    fn key() -> JoinTicketSigningKey {
        JoinTicketSigningKey::from_bytes(0x0102_0304, &(0u8..32).collect::<Vec<_>>()).expect("key")
    }

    fn options(audience: &[u8]) -> JoinTicketValidationOptions {
        JoinTicketValidationOptions {
            audience: audience.to_vec(),
            clock_skew_seconds: 0,
            max_lifetime_seconds: MAX_JOIN_TICKET_LIFETIME_SECONDS,
            replay_capacity: 16,
        }
    }

    fn ticket(key: &JoinTicketSigningKey, nonce_start: u8) -> Vec<u8> {
        let mut nonce = [0u8; 16];
        for (index, value) in nonce.iter_mut().enumerate() {
            *value = nonce_start + index as u8;
        }
        sign_test_ticket(
            key,
            NOW,
            NOW + 30,
            nonce,
            SUBJECT,
            b"server-alpha",
            &[1, 2, 3, 4],
        )
    }

    #[test]
    fn wire_snapshot_matches_managed_acjt_v1() {
        let ticket = ticket(&key(), 0xA0);
        let expected = concat!(
            "41434A540101020304000000006553F100000000006553F11E",
            "A0A1A2A3A4A5A6A7A8A9AAABACADAEAF",
            "00112233445566778899AABBCCDDEEFF000C0004",
            "7365727665722D616C70686101020304",
            "6FF9DCD1663C3C7E1DA88EFF7E6029FB129BEFAD8D79FFB3ACCF98A37D8D48CA"
        );
        assert_eq!(hex_upper(&ticket), expected);
    }

    #[test]
    fn validates_claims_and_fails_closed_for_mutation_expiry_and_audience() {
        let key = key();
        let ticket = ticket(&key, 0xA0);
        let auth = JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha"))
            .expect("authenticator");
        let identity = auth.try_validate_at(&ticket, NOW).expect("valid ticket");
        assert_eq!(identity.subject, SUBJECT);
        assert_eq!(identity.claims, [1, 2, 3, 4]);

        let mut mutated = ticket.clone();
        *mutated.last_mut().unwrap() ^= 0x80;
        let mutation_auth =
            JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).unwrap();
        assert_eq!(
            mutation_auth.try_validate_at(&mutated, NOW),
            Err(JoinTicketValidationError::InvalidSignature)
        );
        let expiry_auth =
            JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).unwrap();
        assert_eq!(
            expiry_auth.try_validate_at(&ticket, NOW + 31),
            Err(JoinTicketValidationError::OutsideValidityWindow)
        );
        let audience_auth = JoinTicketAuthenticator::new(key, options(b"another-server")).unwrap();
        assert_eq!(
            audience_auth.try_validate_at(&ticket, NOW),
            Err(JoinTicketValidationError::WrongAudience)
        );
    }

    #[test]
    fn replay_cache_is_bounded_and_prunes_expired_entries() {
        let key = key();
        let mut validation = options(b"server-alpha");
        validation.replay_capacity = 1;
        let auth = JoinTicketAuthenticator::new(key.clone(), validation).unwrap();
        let first = ticket(&key, 0x10);
        let second = ticket(&key, 0x20);
        assert!(auth.try_validate_at(&first, NOW).is_ok());
        assert_eq!(
            auth.try_validate_at(&first, NOW),
            Err(JoinTicketValidationError::Replay)
        );
        assert_eq!(
            auth.try_validate_at(&second, NOW),
            Err(JoinTicketValidationError::ReplayCapacity)
        );

        let third = sign_test_ticket(
            &key,
            NOW + 31,
            NOW + 41,
            [0x30; 16],
            SUBJECT,
            b"server-alpha",
            &[],
        );
        assert!(auth.try_validate_at(&third, NOW + 31).is_ok());
        assert_eq!(auth.replay_len(), 1);
    }

    #[test]
    fn replay_heap_preserves_indices_across_reordering_and_expiry() {
        let mut cache = JoinTicketReplayCache::new(4);
        for (nonce, expires_at) in [(3, 30), (1, 10), (4, 40), (2, 20)] {
            cache
                .try_spend([nonce; 16], expires_at, 0)
                .expect("initial spend");
        }
        for nonce in 1..=4 {
            assert_eq!(
                cache.try_spend([nonce; 16], 50, 0),
                Err(JoinTicketValidationError::Replay)
            );
        }

        cache
            .try_spend([5; 16], 50, 11)
            .expect("the oldest expired entry should make one slot");
        assert_eq!(cache.len(), 4);
        cache
            .try_spend([2; 16], 60, 21)
            .expect("an expired nonce can be spent again");
        assert_eq!(cache.len(), 4);
        for nonce in [1, 2, 3, 4, 5] {
            let expected = if nonce == 1 {
                JoinTicketValidationError::ReplayCapacity
            } else {
                JoinTicketValidationError::Replay
            };
            assert_eq!(cache.try_spend([nonce; 16], 70, 21), Err(expected));
        }
    }

    #[test]
    fn replay_heap_fills_the_maximum_capacity_without_growth() {
        let mut cache = JoinTicketReplayCache::new(MAX_JOIN_TICKET_REPLAY_CAPACITY);
        let heap_capacity = cache.heap.capacity();
        let map_capacity = cache.indices.capacity();
        for value in 0..MAX_JOIN_TICKET_REPLAY_CAPACITY {
            let mut nonce = [0u8; JOIN_TICKET_NONCE_BYTES];
            nonce[..8].copy_from_slice(&(value as u64).to_be_bytes());
            cache.try_spend(nonce, 100, 0).expect("cache fill");
        }
        assert_eq!(cache.len(), MAX_JOIN_TICKET_REPLAY_CAPACITY);
        assert_eq!(cache.heap.capacity(), heap_capacity);
        assert_eq!(cache.indices.capacity(), map_capacity);
        assert_eq!(
            cache.try_spend([0xFF; JOIN_TICKET_NONCE_BYTES], 101, 0),
            Err(JoinTicketValidationError::ReplayCapacity)
        );
    }

    #[test]
    fn configuration_caps_and_debug_output_are_fail_closed_and_redacted() {
        let key = key();
        assert!(format!("{key:?}").contains("<redacted>"));
        assert!(!format!("{key:?}").contains("00010203"));

        let mut invalid = options(b"server-alpha");
        invalid.replay_capacity = MAX_JOIN_TICKET_REPLAY_CAPACITY + 1;
        assert!(matches!(
            JoinTicketAuthenticator::new(key, invalid),
            Err(JoinTicketConfigError::InvalidReplayCapacity)
        ));
    }

    #[test]
    fn ticket_and_field_limits_match_managed_caps() {
        assert!(
            crate::core::auth::NetworkCredentials::join_ticket(vec![0; MIN_JOIN_TICKET_BYTES])
                .is_ok()
        );
        assert!(crate::core::auth::NetworkCredentials::join_ticket(vec![
            0;
            MAX_JOIN_TICKET_BYTES + 1
        ])
        .is_err());

        let key = key();
        let oversized_claims = sign_test_ticket(
            &key,
            NOW,
            NOW + 30,
            [0x40; 16],
            SUBJECT,
            b"server-alpha",
            &vec![0; MAX_JOIN_TICKET_CLAIMS_BYTES + 1],
        );
        let auth = JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).unwrap();
        assert_eq!(
            auth.try_validate_at(&oversized_claims, NOW),
            Err(JoinTicketValidationError::InvalidFieldLength)
        );

        let excessive_lifetime = sign_test_ticket(
            &key,
            NOW,
            NOW + MAX_JOIN_TICKET_LIFETIME_SECONDS + 1,
            [0x41; 16],
            SUBJECT,
            b"server-alpha",
            &[],
        );
        assert_eq!(
            auth.try_validate_at(&excessive_lifetime, NOW),
            Err(JoinTicketValidationError::InvalidLifetime)
        );

        let mut excessive_skew = options(b"server-alpha");
        excessive_skew.clock_skew_seconds = MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS + 1;
        assert!(matches!(
            JoinTicketAuthenticator::new(key, excessive_skew),
            Err(JoinTicketConfigError::ClockSkewTooLarge)
        ));
    }

    fn hex_upper(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut output = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            output.push(HEX[(byte >> 4) as usize] as char);
            output.push(HEX[(byte & 0x0F) as usize] as char);
        }
        output
    }
}
