//! Wire codec: bincode + optional LZ4.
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
//! This is a deliberately boring format: the spec calls out bincode +
//! optional LZ4. Compactness gains live in the replication delta encoder
//! (W4), not here.

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};

use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::{MessageTypeId, NetMessage};

const FLAG_COMPRESSED: u8 = 0b0000_0001;

const FRAME_HEADER_LEN: usize = 1 + 1 + 8 + 4;

/// Symmetric encoder-side cap mirroring the receiver's `MAX_FRAME_BYTES`
/// (see `core/transport/quic.rs`). Bincode-serialised payloads exceeding the
/// cap return `NetError::FrameTooLarge` rather than being silently shipped
/// (and dropped at the peer's reader). 16 MiB matches the common QUIC
/// stream-message ceiling.
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Encode a typed message into a framed payload ready for the wire.
///
/// Returns `NetError::FrameTooLarge` when the post-encode payload would
/// exceed [`MAX_FRAME_BYTES`].
pub fn encode<T: NetMessage>(channel: ChannelKind, msg: &T) -> Result<Bytes, NetError> {
    let payload = bincode::serialize(msg).map_err(|e| NetError::Codec(e.to_string()))?;

    let (payload_bytes, flags) = compress_if_enabled::<T>(&payload);

    if payload_bytes.len() > MAX_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(payload_bytes.len()));
    }

    let mut frame = BytesMut::with_capacity(FRAME_HEADER_LEN + payload_bytes.len());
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
        let mut out = Vec::with_capacity(payload.len());
        out.extend_from_slice(payload);
        let compressed = lz4_flex::compress_prepend_size(payload);
        (compressed, FLAG_COMPRESSED)
    } else {
        (payload.to_vec(), 0)
    }
}

#[cfg(not(feature = "compress"))]
fn compress_if_enabled<T: NetMessage>(payload: &[u8]) -> (Vec<u8>, u8) {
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
    if buf.len() < FRAME_HEADER_LEN {
        return Ok(None);
    }
    // Peek header without consuming.
    let mut peek = buf.clone();
    let flags = peek.get_u8();
    let channel_u8 = peek.get_u8();
    let type_id_raw = peek.get_u64();
    let payload_len = peek.get_u32() as usize;

    if peek.len() < payload_len {
        return Ok(None);
    }

    let channel = ChannelKind::from_u8(channel_u8)
        .ok_or_else(|| NetError::Codec(format!("invalid channel discriminant {channel_u8}")))?;

    // Consume the header from the real buf now that we know we'll commit.
    buf.advance(FRAME_HEADER_LEN);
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

    bincode::deserialize::<T>(&raw).map_err(|e| NetError::Codec(e.to_string()))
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
            MessageTypeId::from_path("acacia_net::core::codec::tests", "Ping", 0)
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
        let mut partial: Bytes = bytes.slice(..FRAME_HEADER_LEN - 2);
        assert!(try_decode_frame(&mut partial).unwrap().is_none());
        // Truncate mid-payload.
        let mut partial2: Bytes = bytes.slice(..FRAME_HEADER_LEN + 2);
        assert!(try_decode_frame(&mut partial2).unwrap().is_none());
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Bulk {
        bytes: Vec<u8>,
    }

    impl crate::core::message::NetMessage for Bulk {
        const COMPRESS: bool = false;
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("acacia_net::core::codec::tests", "Bulk", 0)
        }
        fn type_name() -> &'static str {
            "Bulk"
        }
    }

    #[test]
    fn encode_rejects_oversize_payload() {
        let msg = Bulk {
            bytes: vec![0u8; MAX_FRAME_BYTES + 1],
        };
        let err = encode(ChannelKind::ReliableOrdered, &msg).expect_err("should fail");
        match err {
            NetError::FrameTooLarge(n) => {
                assert!(
                    n > MAX_FRAME_BYTES,
                    "FrameTooLarge.size must exceed cap, got {n}"
                );
            }
            other => panic!("expected FrameTooLarge, got {other:?}"),
        }
    }
}
