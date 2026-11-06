use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, decode_request,
    decode_response, encode_request, encode_response,
};
use serde_json::{Value, json};

#[test]
fn request_uses_the_sole_unversioned_plain_json_shape() {
    let request = EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode")
        .with_argument(
            "options",
            EditorHostValue::from_json(json!({ "name": "Probe", "dimension": "3d" })),
        );
    let encoded = encode_request(&request).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&encoded).unwrap(),
        json!({
            "api": "Acacia.Editor.World.WorldNodes.CreateNode",
            "arguments": { "options": { "name": "Probe", "dimension": "3d" } },
        })
    );
    assert_eq!(decode_request(&encoded).unwrap(), request);
}

#[test]
fn response_uses_plain_values_and_camel_case_refresh_hints() {
    let response = EditorHostResponse {
        value: Some(EditorHostValue::from_json(json!({
            "null": null,
            "bool": true,
            "negative": -7,
            "unsigned": u64::MAX,
            "float": 1.25,
            "string": "value",
            "list": [1, false],
        }))),
        error: None,
        message: "Done.".to_string(),
        refresh_hints: vec!["World".to_string(), "Inspector".to_string()],
    };
    let encoded = encode_response(&response).unwrap();
    let value = serde_json::from_str::<Value>(&encoded).unwrap();
    assert_eq!(value["value"]["unsigned"], json!(u64::MAX));
    assert_eq!(value["refreshHints"], json!(["World", "Inspector"]));
    assert!(value.get("refresh_hints").is_none());
    assert_eq!(decode_response(&encoded).unwrap(), response);
}

#[test]
fn failure_uses_the_canonical_envelope() {
    let response = EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, "bad input");
    let encoded = encode_response(&response).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&encoded).unwrap(),
        json!({
            "value": null,
            "error": { "kind": "InvalidArguments", "message": "bad input" },
            "message": "",
            "refreshHints": [],
        })
    );
}

#[test]
fn old_and_incomplete_request_envelopes_are_rejected() {
    for old in [
        r#"{"api":"X"}"#,
        r#"{"api":"X","arguments":null}"#,
        r#"{"protocolVersion":1,"api":"X","arguments":{"path":{"String":"x"}},"command":true}"#,
        r#"{"api":"X","arguments":{"path":{"String":"x"}},"expects_result":true}"#,
    ] {
        assert!(decode_request(old).is_err(), "accepted old request: {old}");
    }
}

#[test]
fn old_and_incomplete_response_envelopes_are_rejected() {
    for old in [
        r#"{"error":null,"message":"","refreshHints":[]}"#,
        r#"{"value":null,"message":"","refreshHints":[]}"#,
        r#"{"value":null,"error":null,"message":""}"#,
        r#"{"value":null,"error":null,"refreshHints":[]}"#,
        r#"{"value":{"String":"x"},"error":null,"message":"","refresh_hints":[]}"#,
        r#"{"value":null,"error":null,"message":"","refreshHints":[],"extra":true}"#,
    ] {
        assert!(
            decode_response(old).is_err(),
            "accepted old response: {old}"
        );
    }
}

#[test]
fn non_finite_numbers_are_not_serialized_as_json_null() {
    let request =
        EditorHostRequest::new("X").with_argument("number", EditorHostValue::F64(f64::NAN));
    assert!(encode_request(&request).is_err());

    for value in [f64::INFINITY, f64::NEG_INFINITY] {
        let response = EditorHostResponse::success(Some(EditorHostValue::F64(value)));
        assert!(encode_response(&response).is_err());
    }
}
