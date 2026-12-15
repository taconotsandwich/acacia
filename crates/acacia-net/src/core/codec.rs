//! Wire codec: postcard + optional LZ4.
//!
//! Frame layout (network-byte-order where multi-byte):
//!
//! ```text
//! +--------+--------+----------+-------------+-----------------+
//! | flags  | chan   | type_id  | payload_len | payload (bytes) |
//! | (u8)   | (u8)   | (u64)    | (u32)       |   (len)         |
//! +--------+--------+----------+-------------+-----------------+
//! ```
//!
//! `flags` bit 0 = compressed (lz4). `chan` is the `ChannelKind` discriminant
//! (informational; reliability is decided by the transport already). The
//! `type_id` is the `MessageTypeId` of the payload. `payload_len` is the
//! length of the *post-compression* payload bytes.
//!
//! This is a deliberately boring format: postcard payloads with optional LZ4.
//! Additional compactness gains live in the replication delta encoder (W4),
//! not here.

use std::cell::Cell;

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::limits::{MAX_APPLICATION_PAYLOAD_BYTES, MAX_TRANSPORT_FRAME_BYTES, NATIVE_CODEC_HEADER_BYTES};
use crate::core::message::{MessageTypeId, NetMessage};

const FLAG_COMPRESSED: u8 = 0b0000_0001;
/// Reserved engine-control lane. User encoders never set this bit, which keeps
/// transport/session control records out of the public `MessageTypeId` space.
const FLAG_INTERNAL_CONTROL: u8 = 0b1000_0000;

pub const FRAME_HEADER_BYTES: usize = NATIVE_CODEC_HEADER_BYTES;

/// Symmetric encoder-side cap mirroring the receiver's `MAX_FRAME_BYTES`
/// (see `core/transport/quic.rs`). Postcard-serialised payloads exceeding the
/// cap return `NetError::FrameTooLarge` rather than being silently shipped
/// (and dropped at the peer's reader). 16 MiB matches the common QUIC
/// stream-message ceiling.
pub const MAX_FRAME_BYTES: usize = MAX_TRANSPORT_FRAME_BYTES;
pub const MAX_FRAME_PAYLOAD_BYTES: usize = MAX_APPLICATION_PAYLOAD_BYTES;

const CONTROL_ASSIGN_CLIENT_ID: u8 = 1;
#[cfg(feature = "websocket")]
const CONTROL_AUTHENTICATE: u8 = 2;
const CONTROL_ASSIGN_CLIENT_ID_PAYLOAD_LEN: usize = 1 + std::mem::size_of::<u64>();

/// Runtime-owned control records carried inside the same reliable framing as
/// gameplay messages. These values are never dispatched to typed or raw user
/// inboxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InternalControlFrame {
    /// The authoritative connection identity allocated by the accepting
    /// server. This is distinct from the client's endpoint-local connection
    /// handle.
    AssignClientId(u64),
}

/// Encode the server-issued authoritative client identity. The frame uses a
/// reserved flag and wire type zero, so even a `MessageTypeId` hash collision
/// cannot alias it with a user message.
pub(crate) fn encode_assign_client_id(client_id: u64) -> Bytes {
    debug_assert_ne!(client_id, 0, "zero is the offline identity sentinel");
    let mut frame = BytesMut::with_capacity(FRAME_HEADER_BYTES + CONTROL_ASSIGN_CLIENT_ID_PAYLOAD_LEN);
    frame.put_u8(FLAG_INTERNAL_CONTROL);
    frame.put_u8(ChannelKind::ReliableOrdered.as_u8());
    frame.put_u64(0);
    frame.put_u32(CONTROL_ASSIGN_CLIENT_ID_PAYLOAD_LEN as u32);
    frame.put_u8(CONTROL_ASSIGN_CLIENT_ID);
    frame.put_u64(client_id);
    frame.freeze()
}

#[cfg(feature = "websocket")]
pub(crate) fn decode_authentication_frame(mut bytes: Bytes) -> Result<zeroize::Zeroizing<Vec<u8>>, NetError> {
    let frame =
        try_decode_frame(&mut bytes)?.ok_or_else(|| NetError::Codec("incomplete authentication frame".into()))?;
    if !bytes.is_empty()
        || frame.header.flags != FLAG_INTERNAL_CONTROL
        || frame.header.channel != ChannelKind::ReliableOrdered
        || frame.header.type_id.value() != 0
        || frame.payload.first() != Some(&CONTROL_AUTHENTICATE)
        || !(crate::core::join_ticket::MIN_JOIN_TICKET_BYTES..=crate::core::join_ticket::MAX_JOIN_TICKET_BYTES)
            .contains(&frame.payload.len().saturating_sub(1))
    {
        return Err(NetError::Codec("invalid authentication frame".into()));
    }
    Ok(zeroize::Zeroizing::new(frame.payload[1..].to_vec()))
}

/// Decode an internal control record, returning `Ok(None)` for ordinary user
/// frames. A set control flag commits the frame to this parser: malformed or
/// directionally invalid control data must never fall through to user inboxes.
pub(crate) fn decode_internal_control(
    header: &FrameHeader,
    payload: &[u8],
) -> Result<Option<InternalControlFrame>, NetError> {
    if header.flags & FLAG_INTERNAL_CONTROL == 0 {
        return Ok(None);
    }
    if header.flags != FLAG_INTERNAL_CONTROL {
        return Err(NetError::Codec("internal control frame has incompatible flags".into()));
    }
    if header.channel != ChannelKind::ReliableOrdered || header.type_id.value() != 0 {
        return Err(NetError::Codec(
            "internal control frame has invalid channel or type id".into(),
        ));
    }
    if payload.len() != CONTROL_ASSIGN_CLIENT_ID_PAYLOAD_LEN
        || payload.first().copied() != Some(CONTROL_ASSIGN_CLIENT_ID)
    {
        return Err(NetError::Codec(
            "internal control frame has invalid assignment payload".into(),
        ));
    }
    let client_id = u64::from_be_bytes(payload[1..].try_into().expect("assignment payload length was checked"));
    if client_id == 0 {
        return Err(NetError::Codec(
            "internal control frame assigned the offline identity".into(),
        ));
    }
    Ok(Some(InternalControlFrame::AssignClientId(client_id)))
}

thread_local! {
    /// The bytes left in the innermost decode this thread runs through
    /// [`take_tracked`]; 0 outside one.
    static REMAINING: Cell<usize> = const { Cell::new(0) };
}

/// The bytes left in the decode this thread is running, by which a
/// hand-written codec bounds a sequence before it allocates; 0 outside the
/// decode helpers here.
#[cfg(feature = "native-script-replication")]
pub(crate) fn decode_remaining() -> usize {
    REMAINING.get()
}

/// A postcard input that publishes how many bytes it has left as it reads,
/// and hands the outer decode's count back when it ends.
struct Tracked<'de> {
    bytes: &'de [u8],
    outer: usize,
}

impl<'de> Tracked<'de> {
    fn new(bytes: &'de [u8]) -> Self {
        Self {
            bytes,
            outer: REMAINING.replace(bytes.len()),
        }
    }

    fn take(&mut self, count: usize) -> postcard::Result<&'de [u8]> {
        let (taken, rest) = self
            .bytes
            .split_at_checked(count)
            .ok_or(postcard::Error::DeserializeUnexpectedEnd)?;
        self.bytes = rest;
        REMAINING.set(rest.len());
        Ok(taken)
    }
}

impl Drop for Tracked<'_> {
    fn drop(&mut self) {
        REMAINING.set(self.outer);
    }
}

impl<'de> postcard::de_flavors::Flavor<'de> for Tracked<'de> {
    type Remainder = &'de [u8];
    type Source = &'de [u8];

    fn pop(&mut self) -> postcard::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.bytes.len())
    }

    fn try_take_n(&mut self, count: usize) -> postcard::Result<&'de [u8]> {
        self.take(count)
    }

    fn finalize(self) -> postcard::Result<&'de [u8]> {
        Ok(self.bytes)
    }
}

/// `postcard::take_from_bytes`, publishing the bytes left as it reads.
fn take_tracked<'de, T: Deserialize<'de>>(bytes: &'de [u8]) -> postcard::Result<(T, &'de [u8])> {
    let mut deserializer = postcard::Deserializer::from_flavor(Tracked::new(bytes));
    let value = T::deserialize(&mut deserializer)?;
    Ok((value, deserializer.finalize()?))
}

/// Decode one value from `bytes`, tolerating trailing bytes.
///
/// The explicit length check is the decode budget. Postcard reads varint
/// sequence lengths from this already capped buffer and only exposes an
/// allocation hint that fits the remaining input, so a hostile peer cannot
/// drive a large pre-allocation from a small frame.
pub fn decode_bounded<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, NetError> {
    if bytes.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(NetError::Codec(format!(
            "payload length {} exceeds the {MAX_FRAME_PAYLOAD_BYTES}-byte decode limit",
            bytes.len()
        )));
    }
    take_tracked(bytes)
        .map(|(value, _)| value)
        .map_err(|error| NetError::Codec(error.to_string()))
}

/// Error returned by bounded replication value encoding and decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplicationCodecError {
    PayloadTooLarge {
        length: usize,
        limit: usize,
    },
    ShortDeltaBuffer {
        length: usize,
        mask_bytes: usize,
    },
    Postcard(postcard::Error),
    DeltaField {
        field: &'static str,
        source: Box<ReplicationCodecError>,
    },
}

impl std::fmt::Display for ReplicationCodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PayloadTooLarge { length, limit } => {
                write!(f, "payload length {length} exceeds the {limit}-byte decode limit")
            }
            Self::ShortDeltaBuffer { length, mask_bytes } => {
                write!(f, "apply_delta: short buffer ({length} < {mask_bytes})")
            }
            Self::Postcard(error) => write!(f, "{error}"),
            Self::DeltaField { field, source } => write!(f, "apply_delta field {field}: {source}"),
        }
    }
}

impl std::error::Error for ReplicationCodecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Postcard(error) => Some(error),
            Self::DeltaField { source, .. } => Some(source),
            Self::PayloadTooLarge { .. } | Self::ShortDeltaBuffer { .. } => None,
        }
    }
}

/// `decode_bounded` variant for replication codecs (notably the
/// `Replicated::decode_full` impl emitted by the derive macro).
#[doc(hidden)]
pub fn decode_bounded_value<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ReplicationCodecError> {
    if bytes.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ReplicationCodecError::PayloadTooLarge {
            length: bytes.len(),
            limit: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    take_tracked(bytes)
        .map(|(value, _)| value)
        .map_err(ReplicationCodecError::Postcard)
}

/// Take one value from the front of `cursor` and advance it to the remainder.
/// Used by `Replicated::apply_delta` to decode consecutive field payloads.
#[doc(hidden)]
pub fn take_bounded_value<T: DeserializeOwned>(cursor: &mut &[u8]) -> Result<T, ReplicationCodecError> {
    if cursor.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ReplicationCodecError::PayloadTooLarge {
            length: cursor.len(),
            limit: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    let (value, rest) = take_tracked(cursor).map_err(ReplicationCodecError::Postcard)?;
    *cursor = rest;
    Ok(value)
}

/// Encode `value` with the wire configuration. The send-side mirror of
/// [`decode_bounded_value`]; hidden from docs because it exists so the derive
/// macro can emit encode calls without `postcard` being a dependency of the
/// deriving crate.
#[doc(hidden)]
pub fn encode_bounded_value<T: Serialize>(value: &T) -> Result<Vec<u8>, ReplicationCodecError> {
    postcard::to_allocvec(value).map_err(ReplicationCodecError::Postcard)
}

struct VecAppender<'a>(&'a mut Vec<u8>);

impl Extend<u8> for VecAppender<'_> {
    fn extend<I: IntoIterator<Item = u8>>(&mut self, iter: I) {
        self.0.extend(iter);
    }
}

/// Append the encoding of `value` to `output`. Used by the derive macro's
/// per-field delta encoder, which packs several field payloads back to back.
#[doc(hidden)]
pub fn encode_bounded_value_into<T: Serialize>(value: &T, output: &mut Vec<u8>) -> Result<(), ReplicationCodecError> {
    postcard::to_extend(value, VecAppender(output))
        .map(|_| ())
        .map_err(ReplicationCodecError::Postcard)
}

/// Encode a typed message into a framed payload ready for the wire.
///
/// Returns `NetError::FrameTooLarge` when the post-encode payload would
/// exceed [`MAX_APPLICATION_PAYLOAD_BYTES`].
pub fn encode<T: NetMessage>(channel: ChannelKind, msg: &T) -> Result<Bytes, NetError> {
    let payload = postcard::to_allocvec(msg).map_err(|error| NetError::Codec(error.to_string()))?;

    // The send-side cap is explicit and checked *before* compression on
    // purpose: a highly compressible oversize message must not sneak under
    // `MAX_FRAME_BYTES` by shrinking.
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(NetError::FrameTooLarge(
            FRAME_HEADER_BYTES.saturating_add(payload.len()),
        ));
    }

    let (payload_bytes, flags) = compress_if_enabled::<T>(&payload);

    let frame_bytes = FRAME_HEADER_BYTES.saturating_add(payload_bytes.len());
    if frame_bytes > MAX_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(frame_bytes));
    }

    let mut frame = BytesMut::with_capacity(frame_bytes);
    frame.put_u8(flags);
    frame.put_u8(channel.as_u8());
    frame.put_u64(T::type_id().value());
    frame.put_u32(payload_bytes.len() as u32);
    frame.extend_from_slice(&payload_bytes);
    Ok(frame.freeze())
}

#[cfg(feature = "compress")]
fn compress_if_enabled<T: NetMessage>(payload: &[u8]) -> (Vec<u8>, u8) {
    if T::COMPRESS {
        let compressed = lz4_flex::compress_prepend_size(payload);
        (compressed, FLAG_COMPRESSED)
    } else {
        (payload.to_vec(), 0)
    }
}

#[cfg(not(feature = "compress"))]
fn compress_if_enabled<T: NetMessage>(payload: &[u8]) -> (Vec<u8>, u8) {
    let _ = T::COMPRESS;
    // Without the feature, ignore the COMPRESS marker silently and ship raw.
    // The flag bit is only set when we actually compressed. The receiver
    // either supports lz4 (and the flag is honoured) or it doesn't (and the
    // sender shouldn't have compressed -- which is what this branch does).
    (payload.to_vec(), 0)
}

/// Header of a decoded frame, payload still framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameHeader {
    pub flags: u8,
    pub channel: ChannelKind,
    pub type_id: MessageTypeId,
    pub payload_len: u32,
}

/// Try to decode one frame header from the front of a buffer. Returns
/// `Ok(None)` if the buffer is too short for a complete frame (more bytes
/// expected). Returns `Err` if the bytes are malformed.
pub fn try_decode_frame(buf: &mut Bytes) -> Result<Option<DecodedFrame>, NetError> {
    if buf.len() < FRAME_HEADER_BYTES {
        return Ok(None);
    }
    // Peek header without consuming.
    let mut peek = buf.clone();
    let flags = peek.get_u8();
    let channel_u8 = peek.get_u8();
    let type_id_raw = peek.get_u64();
    let payload_len = peek.get_u32() as usize;

    // W10 M5: receiver-side cap on the declared `payload_len` header. The
    // encoder already refuses to emit oversize frames, but a hostile peer
    // on a custom transport could ship a header claiming any length up to
    // `u32::MAX`. Reject before we allocate or split bytes.
    let frame_bytes = FRAME_HEADER_BYTES.saturating_add(payload_len);
    if frame_bytes > MAX_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(frame_bytes));
    }

    if peek.len() < payload_len {
        return Ok(None);
    }

    let channel = ChannelKind::from_u8(channel_u8)
        .ok_or_else(|| NetError::Codec(format!("invalid channel discriminant {channel_u8}")))?;

    // Consume the header from the real buf now that we know we'll commit.
    buf.advance(FRAME_HEADER_BYTES);
    let payload = buf.split_to(payload_len);

    Ok(Some(DecodedFrame {
        header: FrameHeader {
            flags,
            channel,
            type_id: MessageTypeId::from_raw_unchecked(type_id_raw),
            payload_len: payload_len as u32,
        },
        payload,
    }))
}

/// One fully framed message lifted off the wire. Payload is still bytes;
/// callers map `header.type_id` to a registered decoder.
pub struct DecodedFrame {
    pub header: FrameHeader,
    pub payload: Bytes,
}

/// Decode an already-extracted payload into a concrete `T: NetMessage`.
/// Honors the `FLAG_COMPRESSED` bit.
pub fn decode_payload<T: NetMessage>(header: &FrameHeader, payload: &[u8]) -> Result<T, NetError> {
    let raw: std::borrow::Cow<'_, [u8]> = if header.flags & FLAG_COMPRESSED != 0 {
        #[cfg(feature = "compress")]
        {
            let declared_size = payload
                .get(..std::mem::size_of::<u32>())
                .and_then(|bytes| bytes.try_into().ok())
                .map(u32::from_le_bytes)
                .ok_or_else(|| NetError::Codec("lz4 payload is missing its size prefix".into()))?
                as usize;
            if declared_size > MAX_FRAME_PAYLOAD_BYTES {
                return Err(NetError::FrameTooLarge(
                    FRAME_HEADER_BYTES.saturating_add(declared_size),
                ));
            }
            let decompressed = lz4_flex::decompress_size_prepended(payload)
                .map_err(|e| NetError::Codec(format!("lz4 decompress: {e}")))?;
            std::borrow::Cow::Owned(decompressed)
        }
        #[cfg(not(feature = "compress"))]
        {
            return Err(NetError::Codec(
                "frame marked compressed but `compress` feature is off".into(),
            ));
        }
    } else {
        std::borrow::Cow::Borrowed(payload)
    };

    decode_bounded::<T>(&raw)
}

#[cfg(test)]
#[path = "../tests/core/codec/mod.rs"]
mod tests;
