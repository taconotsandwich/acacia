use super::*;

#[test]
fn decodes_repeated_response_headers() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_MAGIC);
    bytes.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_V1.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    for value in [b"one".as_slice(), b"two".as_slice()] {
        bytes.extend_from_slice(&6u32.to_le_bytes());
        bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"x-test");
        bytes.extend_from_slice(value);
    }
    let headers = decode_response_headers(&bytes, 2).unwrap();
    assert_eq!(headers.get_all("x-test").iter().count(), 2);
    assert!(matches!(
        decode_response_headers(&bytes, 1),
        Err(HttpError::InvalidResponse(_))
    ));
}
