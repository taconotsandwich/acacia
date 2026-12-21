use super::*;
use crate::engine::NetMessageEngine;

#[derive(Debug, Clone, PartialEq, Eq, acacia_net::core::wire::NetWire)]
struct Ping {
    seq: u32,
    text: String,
}

impl NetMessageEngine for Ping {
    const COMPRESS: bool = false;
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("acacia_net::core::codec::tests", "Ping")
    }
    fn type_name() -> &'static str {
        "Ping"
    }
}

impl crate::core::message::NetMessage for Ping {}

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
    let frame = try_decode_frame(&mut bytes).unwrap().expect("control frame");
    assert_eq!(frame.header.channel, ChannelKind::ReliableOrdered);
    assert_eq!(frame.header.type_id.value(), 0);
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
    assert_eq!(decode_internal_control(&frame.header, &frame.payload).unwrap(), None);
}

#[test]
fn malformed_internal_control_does_not_fall_through_to_user_messages() {
    let mut bytes = encode_assign_client_id(42).to_vec();
    bytes[1] = ChannelKind::Unreliable.as_u8();
    let mut bytes = Bytes::from(bytes);
    let frame = try_decode_frame(&mut bytes).unwrap().expect("control frame");
    assert!(decode_internal_control(&frame.header, &frame.payload).is_err());
}

#[derive(Debug, Clone, PartialEq, Eq, acacia_net::core::wire::NetWire)]
struct Bulk {
    bytes: Vec<u8>,
}

impl NetMessageEngine for Bulk {
    const COMPRESS: bool = false;
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("acacia_net::core::codec::tests", "Bulk")
    }
    fn type_name() -> &'static str {
        "Bulk"
    }
}

impl crate::core::message::NetMessage for Bulk {}

#[cfg(feature = "compress")]
#[derive(Debug, Clone, PartialEq, Eq, acacia_net::core::wire::NetWire)]
struct CompressedBulk {
    bytes: Vec<u8>,
}

#[cfg(feature = "compress")]
impl NetMessageEngine for CompressedBulk {
    const COMPRESS: bool = true;

    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("acacia_net::core::codec::tests", "CompressedBulk")
    }

    fn type_name() -> &'static str {
        "CompressedBulk"
    }
}

#[cfg(feature = "compress")]
impl crate::core::message::NetMessage for CompressedBulk {}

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
    assert_eq!(exact_data_len + vector_prefix_bytes, MAX_FRAME_PAYLOAD_BYTES);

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
