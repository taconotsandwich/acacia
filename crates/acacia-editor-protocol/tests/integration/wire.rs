use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, decode_request, decode_response,
    encode_request, encode_response,
};
use serde_json::{Value, json};

#[test]
fn request_uses_the_sole_unversioned_plain_json_shape() {
    let request = EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode").with_argument(
        "options",
        EditorHostValue::from_json(json!({ "name": "Probe", "dimension": "3d" })),
    );
    let encoded = encode_request(&request).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&encoded).unwrap(),
        json!({
            "api": "Acacia.Editor.Session.WorldNodes.CreateNode",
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
fn error_kinds_keep_canonical_wire_and_csharp_names() {
    assert_eq!(EditorHostErrorKind::ALL.len(), 9);
    for &kind in EditorHostErrorKind::ALL {
        let encoded = serde_json::to_value(kind).unwrap();
        assert_eq!(encoded, json!(kind.wire_name()));
        assert_eq!(serde_json::from_value::<EditorHostErrorKind>(encoded).unwrap(), kind);
        assert!(!kind.csharp_name().is_empty());
    }
    assert_eq!(EditorHostErrorKind::IO.wire_name(), "Io");
    assert_eq!(EditorHostErrorKind::IO.csharp_name(), "IO");
}

#[test]
fn incomplete_request_envelopes_are_rejected() {
    for incomplete in [r#"{"api":"X"}"#, r#"{"api":"X","arguments":null}"#] {
        assert!(
            decode_request(incomplete).is_err(),
            "accepted incomplete request: {incomplete}"
        );
    }
}

#[test]
fn malformed_response_envelopes_are_rejected() {
    for malformed in [
        r#"{"error":null,"message":"","refreshHints":[]}"#,
        r#"{"value":null,"message":"","refreshHints":[]}"#,
        r#"{"value":null,"error":null,"message":""}"#,
        r#"{"value":null,"error":null,"refreshHints":[]}"#,
        r#"{"value":null,"error":null,"message":"","refreshHints":[],"extra":true}"#,
    ] {
        assert!(
            decode_response(malformed).is_err(),
            "accepted malformed response: {malformed}"
        );
    }
}

#[test]
fn non_finite_numbers_are_not_serialized_as_json_null() {
    let request = EditorHostRequest::new("X").with_argument("number", EditorHostValue::F64(f64::NAN));
    assert!(encode_request(&request).is_err());

    for value in [f64::INFINITY, f64::NEG_INFINITY] {
        let response = EditorHostResponse::success(Some(EditorHostValue::F64(value)));
        assert!(encode_response(&response).is_err());
    }
}

#[test]
fn each_accessor_reads_only_the_values_it_can_represent() {
    assert_eq!(EditorHostValue::Bool(false).as_bool(), Some(false));
    assert_eq!(EditorHostValue::U64(1).as_bool(), None);
    assert_eq!(EditorHostValue::from("true").as_bool(), None);
    assert_eq!(EditorHostValue::I64(-5).as_i64(), Some(-5));
    assert_eq!(EditorHostValue::U64(7).as_i64(), Some(7));
    assert_eq!(EditorHostValue::U64(u64::MAX).as_i64(), None, "past i64::MAX");
    assert_eq!(EditorHostValue::F64(2.0).as_i64(), None);
    assert_eq!(EditorHostValue::I64(5).as_u64(), Some(5));
    assert_eq!(EditorHostValue::I64(-5).as_u64(), None);
    assert_eq!(EditorHostValue::U64(7).as_f64(), Some(7.0));
    assert_eq!(EditorHostValue::from("text").as_str(), Some("text"));
    assert_eq!(EditorHostValue::Null.as_str(), None);
}
