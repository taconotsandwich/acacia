use super::*;

#[test]
fn response_decoder_rejects_noncanonical_json() {
    let bytes = serde_json::json!({
        "kind": "hierarchy-callback-result",
        "protocolVersion": PROTOCOL_VERSION,
        "outcome": {"status": "rejected", "error": {"code": "invalid-invocation", "message": "x"}},
    });
    let mut bytes = serde_json::to_vec(&bytes).unwrap();
    bytes.push(b'\n');
    let error = decode_response(&bytes).unwrap_err();
    assert!(error.contains("not canonical JSON"), "{error}");
}
