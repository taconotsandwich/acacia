use super::*;

#[test]
fn smf_writes_a_big_endian_header_then_each_track_unpadded() {
    let bytes = smf(1, 480, &[&[0, 0xff, 0x2f, 0], &[1, 2, 3]]);
    let mut expected = b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0".to_vec();
    expected.extend_from_slice(b"MTrk\0\0\0\x04\0\xff\x2f\0");
    expected.extend_from_slice(b"MTrk\0\0\0\x03\x01\x02\x03");
    assert_eq!(bytes, expected);
}

#[test]
fn chunk_appends_a_big_endian_length() {
    let mut bytes = vec![9];
    chunk(&mut bytes, b"MTrk", &[7; 0x0102]);
    assert_eq!(bytes[..9], *b"\x09MTrk\0\0\x01\x02");
    assert_eq!(bytes.len(), 9 + 0x0102);
}
