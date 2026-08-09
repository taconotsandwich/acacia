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

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::limits::{
    MAX_APPLICATION_PAYLOAD_BYTES, MAX_TRANSPORT_FRAME_BYTES, NATIVE_CODEC_HEADER_BYTES,
};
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
    let mut frame =
        BytesMut::with_capacity(FRAME_HEADER_BYTES + CONTROL_ASSIGN_CLIENT_ID_PAYLOAD_LEN);
    frame.put_u8(FLAG_INTERNAL_CONTROL);
    frame.put_u8(ChannelKind::ReliableOrdered.as_u8());
    frame.put_u64(0);
    frame.put_u32(CONTROL_ASSIGN_CLIENT_ID_PAYLOAD_LEN as u32);
    frame.put_u8(CONTROL_ASSIGN_CLIENT_ID);
    frame.put_u64(client_id);
    frame.freeze()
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
        return Err(NetError::Codec(
            "internal control frame has incompatible flags".into(),
        ));
    }
    if header.channel != ChannelKind::ReliableOrdered || header.type_id.raw() != 0 {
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
    let client_id = u64::from_be_bytes(
        payload[1..]
            .try_into()
            .expect("assignment payload length was checked"),
    );
    if client_id == 0 {
        return Err(NetError::Codec(
            "internal control frame assigned the offline identity".into(),
        ));
    }
    Ok(Some(InternalControlFrame::AssignClientId(client_id)))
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
    postcard::take_from_bytes(bytes)
        .map(|(value, _)| value)
        .map_err(|error| NetError::Codec(error.to_string()))
}

/// `decode_bounded` variant that returns `Result<T, String>` for callers
/// (notably the `Replicated::decode_full` impl emitted by the derive macro)
/// that store decode errors as `String`. Same semantics as `decode_bounded`
/// otherwise.
#[doc(hidden)]
pub fn decode_bounded_str<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    if bytes.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(format!(
            "payload length {} exceeds the {MAX_FRAME_PAYLOAD_BYTES}-byte decode limit",
            bytes.len()
        ));
    }
    postcard::take_from_bytes(bytes)
        .map(|(value, _)| value)
        .map_err(|error| error.to_string())
}

/// Take one value from the front of `cursor` and advance it to the remainder.
/// Used by `Replicated::apply_delta` to decode consecutive field payloads.
#[doc(hidden)]
pub fn take_bounded_str<T: DeserializeOwned>(cursor: &mut &[u8]) -> Result<T, String> {
    if cursor.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(format!(
            "payload length {} exceeds the {MAX_FRAME_PAYLOAD_BYTES}-byte decode limit",
            cursor.len()
        ));
    }
    let (value, rest) = postcard::take_from_bytes(cursor).map_err(|error| error.to_string())?;
    *cursor = rest;
    Ok(value)
}

/// Encode `value` with the wire configuration. The send-side mirror of
/// [`decode_bounded_str`]; hidden from docs because it exists so the derive
/// macro can emit encode calls without `postcard` being a dependency of the
/// deriving crate.
#[doc(hidden)]
pub fn encode_bounded_str<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    postcard::to_allocvec(value).map_err(|error| error.to_string())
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
pub fn encode_bounded_into_str<T: Serialize>(
    value: &T,
    output: &mut Vec<u8>,
) -> Result<(), String> {
    postcard::to_extend(value, VecAppender(output))
        .map(|_| ())
        .map_err(|error| error.to_string())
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
    frame.put_u64(T::type_id().0);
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
            type_id: MessageTypeId(type_id_raw),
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
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Ping {
        seq: u32,
        text: String,
    }

    impl crate::core::message::NetMessage for Ping {
        const COMPRESS: bool = false;
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("acacia_net::core::codec::tests", "Ping")
        }
        fn type_name() -> &'static str {
            "Ping"
        }
    }

    #[test]
    fn round_trip() {
        let msg = Ping {
            seq: 42,
            text: "hello".to_string(),
        };
        let bytes = encode(ChannelKind::ReliableOrdered, &msg).unwrap();
        let mut bytes = bytes;
        let frame = try_decode_frame(&mut bytes).unwrap().expect("frame");
        assert_eq!(frame.header.type_id, Ping::type_id());
        assert_eq!(frame.header.channel, ChannelKind::ReliableOrdered);
        let decoded: Ping = decode_payload(&frame.header, &frame.payload).unwrap();
        assert_eq!(decoded, msg);
    }

    #[test]
    fn partial_frame_returns_none() {
        let msg = Ping {
            seq: 1,
            text: "x".to_string(),
        };
        let bytes = encode(ChannelKind::ReliableOrdered, &msg).unwrap();
        // Truncate before the header is complete.
        let mut partial: Bytes = bytes.slice(..FRAME_HEADER_BYTES - 2);
        assert!(try_decode_frame(&mut partial).unwrap().is_none());
        // Truncate mid-payload.
        let mut partial2: Bytes = bytes.slice(..FRAME_HEADER_BYTES + 2);
        assert!(try_decode_frame(&mut partial2).unwrap().is_none());
    }

    #[test]
    fn authoritative_client_identity_uses_reserved_control_lane() {
        let mut bytes = encode_assign_client_id(42);
        let frame = try_decode_frame(&mut bytes)
            .unwrap()
            .expect("control frame");
        assert_eq!(frame.header.channel, ChannelKind::ReliableOrdered);
        assert_eq!(frame.header.type_id.raw(), 0);
        assert_eq!(
            decode_internal_control(&frame.header, &frame.payload).unwrap(),
            Some(InternalControlFrame::AssignClientId(42))
        );
    }

    #[test]
    fn ordinary_user_frame_is_not_internal_control() {
        let mut bytes = encode(
            ChannelKind::ReliableOrdered,
            &Ping {
                seq: 7,
                text: "user".into(),
            },
        )
        .unwrap();
        let frame = try_decode_frame(&mut bytes).unwrap().expect("user frame");
        assert_eq!(
            decode_internal_control(&frame.header, &frame.payload).unwrap(),
            None
        );
    }

    #[test]
    fn malformed_internal_control_does_not_fall_through_to_user_messages() {
        let mut bytes = encode_assign_client_id(42).to_vec();
        bytes[1] = ChannelKind::Unreliable.as_u8();
        let mut bytes = Bytes::from(bytes);
        let frame = try_decode_frame(&mut bytes)
            .unwrap()
            .expect("control frame");
        assert!(decode_internal_control(&frame.header, &frame.payload).is_err());
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Bulk {
        bytes: Vec<u8>,
    }

    impl crate::core::message::NetMessage for Bulk {
        const COMPRESS: bool = false;
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("acacia_net::core::codec::tests", "Bulk")
        }
        fn type_name() -> &'static str {
            "Bulk"
        }
    }

    #[cfg(feature = "compress")]
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct CompressedBulk {
        bytes: Vec<u8>,
    }

    #[cfg(feature = "compress")]
    impl crate::core::message::NetMessage for CompressedBulk {
        const COMPRESS: bool = true;

        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("acacia_net::core::codec::tests", "CompressedBulk")
        }

        fn type_name() -> &'static str {
            "CompressedBulk"
        }
    }

    #[test]
    fn encode_rejects_oversize_payload() {
        let msg = Bulk {
            bytes: vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES + 1],
        };
        let err = encode(ChannelKind::ReliableOrdered, &msg).expect_err("should fail");
        match err {
            NetError::FrameTooLarge(n) => {
                assert!(
                    n > MAX_APPLICATION_PAYLOAD_BYTES,
                    "FrameTooLarge.size must exceed cap, got {n}"
                );
            }
            other => panic!("expected FrameTooLarge, got {other:?}"),
        }
    }

    #[test]
    fn frame_limit_includes_the_codec_header() {
        let candidate_prefix_bytes = postcard::to_allocvec(&MAX_FRAME_PAYLOAD_BYTES)
            .expect("encode candidate vector length")
            .len();
        let exact_data_len = MAX_FRAME_PAYLOAD_BYTES - candidate_prefix_bytes;
        let vector_prefix_bytes = postcard::to_allocvec(&exact_data_len)
            .expect("encode actual vector length")
            .len();
        assert_eq!(
            exact_data_len + vector_prefix_bytes,
            MAX_FRAME_PAYLOAD_BYTES
        );

        let exact = Bulk {
            bytes: vec![0u8; exact_data_len],
        };
        let frame = encode(ChannelKind::ReliableOrdered, &exact).expect("exact frame limit");
        assert_eq!(frame.len(), MAX_FRAME_BYTES);
        drop(frame);

        let over = Bulk {
            bytes: vec![0u8; exact_data_len + 1],
        };
        assert!(matches!(
            encode(ChannelKind::ReliableOrdered, &over),
            Err(NetError::FrameTooLarge(size)) if size == MAX_FRAME_BYTES + 1
        ));
    }

    #[cfg(feature = "compress")]
    #[test]
    fn compression_cannot_hide_an_oversized_uncompressed_payload() {
        let msg = CompressedBulk {
            bytes: vec![0; MAX_FRAME_PAYLOAD_BYTES + 1],
        };

        assert!(matches!(
            encode(ChannelKind::ReliableOrdered, &msg),
            Err(NetError::FrameTooLarge(size)) if size > MAX_FRAME_BYTES
        ));
    }

    #[cfg(feature = "compress")]
    #[test]
    fn compressed_payload_rejects_oversized_declared_expansion() {
        let declared_size = (MAX_FRAME_PAYLOAD_BYTES + 1) as u32;
        let payload = declared_size.to_le_bytes();
        let header = FrameHeader {
            flags: FLAG_COMPRESSED,
            channel: ChannelKind::ReliableOrdered,
            type_id: CompressedBulk::type_id(),
            payload_len: payload.len() as u32,
        };

        assert!(matches!(
            decode_payload::<CompressedBulk>(&header, &payload),
            Err(NetError::FrameTooLarge(size)) if size == MAX_FRAME_BYTES + 1
        ));
    }
}
