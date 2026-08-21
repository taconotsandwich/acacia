use super::*;

#[test]
fn empty_error_message_uses_a_canonical_fallback_detail() {
    let response = error_response(
        PacketHeader::request(Opcode::Fetch, 1),
        PacketStatus::InvalidPacket,
        None,
        "",
    );
    let view = PacketView::decode_response(&response).unwrap();
    let header = view.header();
    assert_eq!(header.payload_offset, PACKET_HEADER_BYTES as u32);
    assert_ne!(header.payload_length, 0);
    assert_eq!(header.required_bytes, header.used_bytes);
    assert_eq!(
        view.utf8(
            header.payload_offset,
            header.payload_length,
            "fallback error detail",
        )
        .unwrap(),
        "script packet error"
    );
}
