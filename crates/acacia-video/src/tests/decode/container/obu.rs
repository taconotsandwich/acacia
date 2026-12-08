use super::*;

/// One OBU with a size field: header byte, leb128 length, payload.
fn obu(obu_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![(obu_type << 3) | 0b0000_0010];
    let mut size = payload.len();
    loop {
        let mut byte = (size & 0x7f) as u8;
        size >>= 7;
        if size != 0 {
            byte |= 0x80;
        }
        bytes.push(byte);
        if size == 0 {
            break;
        }
    }
    bytes.extend_from_slice(payload);
    bytes
}

const TEMPORAL_DELIMITER: u8 = 2;
const FRAME: u8 = 6;

#[test]
fn a_sequence_header_makes_a_packet_startable() {
    let mut packet = obu(TEMPORAL_DELIMITER, &[]);
    packet.extend(obu(OBU_SEQUENCE_HEADER, &[0xaa; 12]));
    packet.extend(obu(FRAME, &[0xbb; 40]));
    assert!(is_random_access_point(&packet));
}

#[test]
fn a_packet_of_only_frame_data_is_not_startable() {
    let mut packet = obu(TEMPORAL_DELIMITER, &[]);
    packet.extend(obu(FRAME, &[0xbb; 40]));
    assert!(!is_random_access_point(&packet));
}

/// A payload long enough to need two leb128 bytes must not be mistaken for a
/// short one, or the walk lands mid-payload and reads a type out of pixel data.
#[test]
fn a_multibyte_length_is_read_whole() {
    let mut packet = obu(FRAME, &[0xbb; 300]);
    packet.extend(obu(OBU_SEQUENCE_HEADER, &[0xaa; 12]));
    assert!(is_random_access_point(&packet));
}

/// The last OBU may omit its size and run to the end of the packet.
#[test]
fn an_unsized_trailing_obu_ends_the_walk() {
    let mut packet = obu(TEMPORAL_DELIMITER, &[]);
    packet.push(FRAME << 3);
    packet.extend_from_slice(&[0xbb; 40]);
    assert!(!is_random_access_point(&packet));

    let mut startable = obu(OBU_SEQUENCE_HEADER, &[0xaa; 12]);
    startable.push(FRAME << 3);
    startable.extend_from_slice(&[0xbb; 40]);
    assert!(is_random_access_point(&startable));
}

/// The extension byte shifts everything after it along.
#[test]
fn an_extension_header_is_stepped_over() {
    let mut packet = vec![(FRAME << 3) | 0b0000_0110, 0x00, 4];
    packet.extend_from_slice(&[0xbb; 4]);
    packet.extend(obu(OBU_SEQUENCE_HEADER, &[0xaa; 8]));
    assert!(is_random_access_point(&packet));
}

/// Nothing here may panic or run long on bytes that are not a bitstream.
#[test]
fn malformed_input_is_simply_not_startable() {
    assert!(!is_random_access_point(&[]));
    // obu_forbidden_bit set.
    assert!(!is_random_access_point(&[0xff, 0x01, 0x02]));
    // A size that runs past the end of the packet.
    assert!(!is_random_access_point(&[(FRAME << 3) | 0b10, 200, 1, 2, 3]));
    // A leb128 that never terminates.
    assert!(!is_random_access_point(&[
        (FRAME << 3) | 0b10,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80
    ]));
}

#[test]
fn parse_obu_rejects_only_the_reserved_header_bit() {
    let (parsed, next_offset) =
        parse_obu(&[(FRAME << 3) | 0b0000_0010, 0x00], 0).expect("header without reserved bit parses");
    assert_eq!(parsed.kind, FRAME);
    assert_eq!(next_offset, 2);

    let err = parse_obu(&[(FRAME << 3) | 0b0000_0011, 0x00], 0).expect_err("header reserved bit is refused");
    assert_eq!(err, Av1ObuError::ReservedBit { offset: 0 });
}
