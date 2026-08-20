
use super::*;

#[test]
fn response_decoder_rejects_noncanonical_json() {
    let bytes = br#"{"kind":"hierarchy-callback-result","protocolVersion":1,"outcome":{"status":"rejected","error":{"code":"invalid-invocation","message":"x"}}}
"#;
    let error = decode_response(bytes).unwrap_err();
    assert!(error.contains("not canonical JSON"), "{error}");
}
