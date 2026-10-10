use std::fmt;

use serde::{Deserialize, Serialize};

use crate::IMPORT_PROTOCOL_IDENTITY;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionToken([u8; 32]);

impl SessionToken {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";

        let mut encoded = String::with_capacity(64);
        for byte in self.0 {
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        encoded
    }

    pub fn from_hex(encoded: &str) -> Result<Self, SessionTokenError> {
        let encoded = encoded.as_bytes();
        if encoded.len() != 64 {
            return Err(SessionTokenError::Length {
                actual: encoded.len(),
            });
        }

        let mut bytes = [0_u8; 32];
        for (index, &[high, low]) in encoded.as_chunks::<2>().0.iter().enumerate() {
            let high = decode_lower_hex(high)
                .ok_or(SessionTokenError::NonCanonicalHex { index: index * 2 })?;
            let low = decode_lower_hex(low).ok_or(SessionTokenError::NonCanonicalHex {
                index: index * 2 + 1,
            })?;
            bytes[index] = (high << 4) | low;
        }
        Ok(Self(bytes))
    }

    fn matches(&self, other: &Self) -> bool {
        self.0
            .iter()
            .zip(other.0.iter())
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            })
            == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionTokenError {
    #[error("worker session token must contain exactly 64 lowercase hex characters, got {actual}")]
    Length { actual: usize },
    #[error("worker session token contains non-lowercase-hex data at byte {index}")]
    NonCanonicalHex { index: usize },
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionToken([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerHello {
    pub session_token: SessionToken,
    pub protocol_identity: String,
    pub pid: u32,
}

impl WorkerHello {
    pub fn new(session_token: SessionToken, pid: u32) -> Self {
        Self {
            session_token,
            protocol_identity: IMPORT_PROTOCOL_IDENTITY.to_string(),
            pid,
        }
    }

    pub fn validate(
        &self,
        expected_token: &SessionToken,
        expected_pid: u32,
    ) -> Result<(), HelloError> {
        if self.protocol_identity != IMPORT_PROTOCOL_IDENTITY {
            return Err(HelloError::ProtocolIdentity {
                actual: self.protocol_identity.clone(),
            });
        }
        if self.pid == 0 || self.pid != expected_pid {
            return Err(HelloError::ProcessId {
                expected: expected_pid,
                actual: self.pid,
            });
        }
        if !self.session_token.matches(expected_token) {
            return Err(HelloError::SessionToken);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HelloError {
    #[error("worker protocol identity `{actual}` does not match the coordinator")]
    ProtocolIdentity { actual: String },
    #[error("worker hello process id {actual} does not match child process {expected}")]
    ProcessId { expected: u32, actual: u32 },
    #[error("worker hello has the wrong session token")]
    SessionToken,
}

fn decode_lower_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}
