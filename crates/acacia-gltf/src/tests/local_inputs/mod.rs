use super::*;

#[test]
fn percent_decoding_is_strict() {
    assert_eq!(percent_decode_text("a%20b.png").unwrap(), "a b.png");
    assert!(percent_decode_text("a%2.png").is_err());
    assert!(percent_decode_text("a%XZ.png").is_err());
}

#[test]
fn data_uri_supports_base64_and_percent_encoded_payloads() {
    assert_eq!(
        decode_data_uri("data:application/octet-stream;base64,AQID").unwrap(),
        vec![1, 2, 3]
    );
    assert_eq!(decode_data_uri("data:text/plain,a%20b").unwrap(), b"a b");
}
