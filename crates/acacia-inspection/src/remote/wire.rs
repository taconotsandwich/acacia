//! Wire framing and 256-bit bearer-token primitives for remote inspection.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::SocketAddr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{InspectionReply, InspectionRequest, PlaySessionId};

/// Wire protocol version exchanged in [`WireMessage::ClientHello`] and
/// [`WireMessage::ServerHello`].
pub const PROTOCOL_VERSION: u16 = 1;

/// Maximum serialized frame payload accepted during pre-auth handshakes.
pub const MAX_HANDSHAKE_FRAME_BYTES: usize = 4 * 1024;

/// Maximum serialized frame payload accepted for an authenticated inspection frame.
pub const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Environment variable selecting the player's remote-inspection listen address.
pub const ENV_INSPECT_LISTEN: &str = "ACACIA_INSPECT_LISTEN";

/// Environment variable holding the 64-character hex 256-bit bearer token.
pub const ENV_INSPECT_TOKEN: &str = "ACACIA_INSPECT_TOKEN";

/// Log prefix emitted when a remote-inspection listener binds.
pub const ENDPOINT_LOG_PREFIX: &str = "ACACIA_INSPECT_ENDPOINT";

/// Errors produced when encoding, decoding, or parsing remote inspection frames.
#[derive(Debug, Error)]
pub enum RemoteWireError {
    #[error("invalid inspect token: {0}")]
    InvalidToken(String),
    #[error("invalid inspect endpoint '{0}': {1}")]
    InvalidEndpoint(String, String),
    #[error("wire frame length {len} exceeds limit {limit}")]
    FrameTooLarge { len: usize, limit: usize },
    #[error("trailing bytes in frame (declared {declared}, actual {actual})")]
    TrailingBytes { declared: usize, actual: usize },
    #[error("wire codec error: {0}")]
    Codec(String),
    #[error("wire I/O error: {0}")]
    Io(#[from] io::Error),
}

/// 256-bit shared bearer secret used to authenticate inspection connections.
#[derive(Clone)]
pub struct InspectToken([u8; 32]);

impl Drop for InspectToken {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl ZeroizeOnDrop for InspectToken {}

impl InspectToken {
    /// Generate a fresh 256-bit token from OS cryptographic randomness.
    pub fn generate() -> Self {
        let mut hasher = Sha256::new();
        hasher.update(Uuid::new_v4().as_bytes());
        hasher.update(Uuid::new_v4().as_bytes());
        hasher.update(Uuid::new_v4().as_bytes());
        let digest = hasher.finalize();
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&digest);
        Self(bytes)
    }

    /// Construct a token from raw 32-byte key material.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the raw 32-byte token material.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Parse a 64-character hex-encoded 256-bit token.
    pub fn from_hex(hex: &str) -> Result<Self, RemoteWireError> {
        let trimmed = hex.trim();
        if trimmed.len() != 64 {
            return Err(RemoteWireError::InvalidToken(format!(
                "expected 64 hex characters, got {}",
                trimmed.len()
            )));
        }
        let mut bytes = [0u8; 32];
        let (chunks, _) = trimmed.as_bytes().as_chunks::<2>();
        for (idx, chunk) in chunks.iter().enumerate() {
            let hi = decode_hex_nibble(chunk[0])
                .ok_or_else(|| RemoteWireError::InvalidToken("non-hex character".to_owned()))?;
            let lo = decode_hex_nibble(chunk[1])
                .ok_or_else(|| RemoteWireError::InvalidToken("non-hex character".to_owned()))?;
            bytes[idx] = (hi << 4) | lo;
        }
        Ok(Self(bytes))
    }

    /// Format the token as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for byte in self.0 {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
        out
    }

    /// Verify a candidate 32-byte token in constant time.
    pub fn verify(&self, candidate: &[u8]) -> bool {
        if candidate.len() != 32 {
            return false;
        }
        constant_time_eq(&self.0, candidate)
    }
}

impl PartialEq for InspectToken {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(&self.0, &other.0)
    }
}

impl Eq for InspectToken {}

impl fmt::Debug for InspectToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InspectToken([REDACTED])")
    }
}

fn decode_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn constant_time_eq(lhs: &[u8], rhs: &[u8]) -> bool {
    if lhs.len() != rhs.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    core::hint::black_box(diff) == 0
}

/// Target transport endpoint for connecting a remote inspection client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteEndpoint {
    /// Raw TCP length-prefixed framing endpoint.
    Tcp(SocketAddr),
    /// WebSocket (`ws://` or `wss://`) length-prefixed framing endpoint.
    WebSocket(String),
}

impl RemoteEndpoint {
    /// Parse an endpoint specification (`ws://...`, `wss://...`, `tcp://...`, `http://...`,
    /// or `host:port` / `:port`).
    pub fn parse(spec: &str) -> Result<Self, RemoteWireError> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err(RemoteWireError::InvalidEndpoint(
                spec.to_owned(),
                "endpoint is empty".to_owned(),
            ));
        }
        if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
            return Ok(Self::WebSocket(trimmed.to_owned()));
        }
        if let Some(rest) = trimmed.strip_prefix("http://") {
            return Ok(Self::WebSocket(format!("ws://{rest}")));
        }
        if let Some(rest) = trimmed.strip_prefix("https://") {
            return Ok(Self::WebSocket(format!("wss://{rest}")));
        }
        let addr_str = trimmed.strip_prefix("tcp://").unwrap_or(trimmed);
        parse_inspect_socket_addr(Some(addr_str)).map(Self::Tcp)
    }
}

impl fmt::Display for RemoteEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tcp(addr) => write!(f, "{addr}"),
            Self::WebSocket(url) => f.write_str(url),
        }
    }
}

/// Parse an optional listen specification (`None`, `""`, `"127.0.0.1:0"`, or `":port"`) into a [`SocketAddr`].
pub fn parse_inspect_socket_addr(spec: Option<&str>) -> Result<SocketAddr, RemoteWireError> {
    let raw = match spec {
        None => return Ok(([127, 0, 0, 1], 0).into()),
        Some(s) => s.trim(),
    };
    if raw.is_empty() || raw.eq_ignore_ascii_case("auto") || raw.eq_ignore_ascii_case("true") || raw == "1" {
        return Ok(([127, 0, 0, 1], 0).into());
    }
    let normalized;
    let candidate = if let Some(port_part) = raw.strip_prefix(':') {
        normalized = format!("127.0.0.1:{port_part}");
        normalized.as_str()
    } else if let Some(rest) = raw.strip_prefix("localhost:") {
        normalized = format!("127.0.0.1:{rest}");
        normalized.as_str()
    } else {
        raw
    };
    candidate
        .parse::<SocketAddr>()
        .map_err(|err| RemoteWireError::InvalidEndpoint(raw.to_owned(), err.to_string()))
}

/// Authenticated remote inspection protocol messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireMessage {
    ClientHello {
        protocol_version: u16,
        token: [u8; 32],
    },
    ServerHello {
        protocol_version: u16,
        session: PlaySessionId,
    },
    AuthRejected {
        reason: String,
    },
    Capture {
        seq: u64,
        request: InspectionRequest,
    },
    Command {
        seq: u64,
        request: InspectionRequest,
    },
    Reply {
        seq: u64,
        reply: InspectionReply,
    },
    Ping {
        seq: u64,
    },
    Pong {
        seq: u64,
    },
}

/// Serialize a [`WireMessage`] payload without its length prefix.
pub fn encode_message(msg: &WireMessage) -> Result<Vec<u8>, RemoteWireError> {
    postcard::to_stdvec(msg).map_err(|err| RemoteWireError::Codec(err.to_string()))
}

/// Deserialize a [`WireMessage`] payload without its length prefix.
pub fn decode_message(payload: &[u8]) -> Result<WireMessage, RemoteWireError> {
    postcard::from_bytes(payload).map_err(|err| RemoteWireError::Codec(err.to_string()))
}

/// Serialize a [`WireMessage`] as a 4-byte big-endian length prefix plus payload.
pub fn encode_frame(msg: &WireMessage) -> Result<Vec<u8>, RemoteWireError> {
    let payload = encode_message(msg)?;
    let len = u32::try_from(payload.len()).map_err(|_| RemoteWireError::FrameTooLarge {
        len: payload.len(),
        limit: MAX_FRAME_BYTES,
    })?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Deserialize a single length-prefixed frame contained in `bytes`.
pub fn decode_frame(bytes: &[u8], max_len: usize) -> Result<WireMessage, RemoteWireError> {
    if bytes.len() < 4 {
        return Err(RemoteWireError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "incomplete frame length prefix",
        )));
    }
    let declared = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    if declared > max_len {
        return Err(RemoteWireError::FrameTooLarge {
            len: declared,
            limit: max_len,
        });
    }
    let actual = bytes.len() - 4;
    if actual != declared {
        return Err(RemoteWireError::TrailingBytes { declared, actual });
    }
    decode_message(&bytes[4..])
}

/// Write a length-prefixed frame to a blocking writer.
pub fn write_frame<W: Write>(writer: &mut W, msg: &WireMessage) -> Result<(), RemoteWireError> {
    let frame = encode_frame(msg)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

/// Read one length-prefixed frame from a blocking reader.
pub fn read_frame<R: Read>(reader: &mut R, max_len: usize) -> Result<WireMessage, RemoteWireError> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header)?;
    let len = u32::from_be_bytes(header) as usize;
    if len > max_len {
        return Err(RemoteWireError::FrameTooLarge { len, limit: max_len });
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    decode_message(&payload)
}

/// Incremental non-blocking-safe reader for length-prefixed [`WireMessage`] frames.
#[derive(Debug, Default)]
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed newly read bytes from a socket without discarding partial frames.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Try to extract and decode the next complete frame from buffered bytes.
    pub fn next_frame(&mut self, max_len: usize) -> Result<Option<WireMessage>, RemoteWireError> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
        if len > max_len {
            return Err(RemoteWireError::FrameTooLarge { len, limit: max_len });
        }
        let total = 4usize
            .checked_add(len)
            .ok_or(RemoteWireError::FrameTooLarge { len, limit: max_len })?;
        if self.buf.len() < total {
            return Ok(None);
        }
        let msg = decode_message(&self.buf[4..total])?;
        self.buf.drain(..total);
        Ok(Some(msg))
    }
}
