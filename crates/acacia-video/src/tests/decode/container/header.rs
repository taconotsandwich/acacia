use super::*;
use crate::source::MemorySource;

#[test]
fn validate_accepts_exact_max_header_bytes() {
    let mut bytes = Vec::new();
    // Minimal EBML header: 4-byte ID, size 4 (0x84), 4 zero payload bytes.
    bytes.extend_from_slice(&[0x1a, 0x45, 0xdf, 0xa3, 0x84, 0x42, 0x86, 0x81, 0x01]);
    // Unknown-size Segment element.
    bytes.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0xff]);
    // Void element (0xec) with 4-byte VINT size so 1 + 4 + payload == MAX_HEADER_BYTES.
    let payload_len = MAX_HEADER_BYTES - 5;
    let size_field = 0x1000_0000u32 | u32::try_from(payload_len).expect("payload fits 28-bit VINT");
    bytes.push(0xec);
    bytes.extend_from_slice(&size_field.to_be_bytes());
    bytes.resize(bytes.len() + payload_len, 0);
    // Cluster element following the header.
    bytes.extend_from_slice(&[0x1f, 0x43, 0xb6, 0x75, 0xff]);

    validate(MemorySource::new(bytes).as_ref(), &InterruptFlag::default())
        .expect("header at exact byte limit is accepted");
}
