//! Shared line-delimited JSON-RPC codec for the editor host session protocol.
//!
//! One request per line in the friendly shape
//! `{"protocolVersion": 1, "api": "<route>", "arguments": { .. }, "command": <bool>}`
//! (`arguments` and `command` optional), answered with one compact response line in the plain
//! value shape `{"value", "error", "message", "refreshHints"}`. The headless CLI
//! session (`acacia editor session`) and the live shell control socket both speak
//! this codec, so an agent's requests are wire-compatible across the two.
//!
//! This module is the single home of the encode/decode helpers so neither the CLI
//! nor the shell hand-rolls its own (drifting) copy. The session replay-log
//! subsystem built on top of this codec lives in [`replay`].

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::host::{
    EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue, EDITOR_PROTOCOL_V1,
};
use crate::service::EditorRefreshHint;

#[path = "protocol/replay.rs"]
mod replay;

pub use replay::{
    record_session_line, replay_session_log, SessionReplayEntry, SessionReplayLog,
    SessionReplayMismatch, SessionReplayOptions, SessionReplayReport,
    DEFAULT_REPLAY_MAX_PAYLOAD_BYTES, DEFAULT_REPLAY_MAX_STEPS, SESSION_LOG_FORMAT_V1,
};

/// Convert ordinary JSON into the host's value tree.
pub fn json_to_host_value(value: Value) -> EditorHostValue {
    match value {
        Value::Null => EditorHostValue::Null,
        Value::Bool(value) => EditorHostValue::Bool(value),
        Value::Number(value) => {
            if let Some(value) = value.as_u64() {
                EditorHostValue::U64(value)
            } else if let Some(value) = value.as_i64() {
                EditorHostValue::I64(value)
            } else {
                EditorHostValue::F64(value.as_f64().unwrap_or_default())
            }
        }
        Value::String(value) => EditorHostValue::String(value),
        Value::Array(values) => {
            EditorHostValue::List(values.into_iter().map(json_to_host_value).collect())
        }
        Value::Object(fields) => EditorHostValue::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, json_to_host_value(value)))
                .collect(),
        ),
    }
}

/// Convert the host's value tree back into ordinary JSON.
pub fn host_value_to_json(value: EditorHostValue) -> Value {
    match value {
        EditorHostValue::Null => Value::Null,
        EditorHostValue::Bool(value) => Value::Bool(value),
        EditorHostValue::I64(value) => json!(value),
        EditorHostValue::U64(value) => json!(value),
        EditorHostValue::F64(value) => json!(value),
        EditorHostValue::String(value) => Value::String(value),
        EditorHostValue::List(values) => {
            Value::Array(values.into_iter().map(host_value_to_json).collect())
        }
        EditorHostValue::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, host_value_to_json(value)))
                .collect::<Map<_, _>>(),
        ),
    }
}

/// Parse one request line into an [`EditorHostRequest`]. The line must be a JSON
/// object with a required numeric `protocolVersion` equal to `1`, a required
/// string `api`, an optional boolean `command` (default `false`, i.e. a value
/// request), and an optional `arguments` object. A bad
/// shape yields an `Err(message)` the caller can turn into an error response
/// rather than propagating, so a session loop can keep going.
pub fn build_session_request(line: &str) -> Result<EditorHostRequest, String> {
    let parsed = serde_json::from_str::<Value>(line)
        .map_err(|err| format!("invalid request JSON: {err}"))?;
    let Value::Object(mut fields) = parsed else {
        return Err("request must be a JSON object".to_string());
    };

    match fields.remove("protocolVersion") {
        Some(Value::Number(version)) if version.as_u64() == Some(EDITOR_PROTOCOL_V1) => {}
        Some(Value::Number(version)) => {
            return Err(format!(
                "unsupported request protocolVersion {version}; expected v1"
            ))
        }
        Some(_) => return Err("request \"protocolVersion\" must be an integer".to_string()),
        None => return Err("request is missing required \"protocolVersion\" field".to_string()),
    }

    let api = match fields.remove("api") {
        Some(Value::String(api)) => api,
        Some(_) => return Err("request \"api\" must be a string".to_string()),
        None => return Err("request is missing required \"api\" field".to_string()),
    };

    let command = match fields.get("command") {
        Some(Value::Bool(command)) => *command,
        Some(_) => return Err("request \"command\" must be a boolean".to_string()),
        None => false,
    };

    let mut request = if command {
        EditorHostRequest::command(api)
    } else {
        EditorHostRequest::value(api)
    };
    request.arguments = match fields.remove("arguments") {
        Some(Value::Object(arguments)) => arguments
            .into_iter()
            .map(|(key, value)| (key, json_to_host_value(value)))
            .collect(),
        Some(Value::Null) | None => BTreeMap::new(),
        Some(_) => return Err("request \"arguments\" must be a JSON object".to_string()),
    };
    Ok(request)
}

/// Encode a host response into the plain value response shape (`error.kind` is the
/// `Debug` name of the error kind; `refreshHints` is the host's hint strings).
pub fn response_to_json(response: EditorHostResponse) -> Value {
    json!({
        "value": response.value.map(host_value_to_json).unwrap_or(Value::Null),
        "error": response.error.map(|error| json!({
            "kind": format!("{:?}", error.kind),
            "message": error.message,
        })),
        "message": response.message,
        "refreshHints": response.refresh_hints,
    })
}

/// An error response value for a request that could not be parsed or dispatched.
pub fn session_error_value(message: &str) -> Value {
    json!({
        "value": Value::Null,
        "error": json!({ "kind": "InvalidArguments", "message": message }),
        "message": "",
        "refreshHints": [],
    })
}

/// [`session_error_value`] encoded as a compact JSON line, with a fixed fallback
/// in the (effectively impossible) event the error value itself fails to encode.
pub fn session_error_json(message: &str) -> String {
    serde_json::to_string(&session_error_value(message)).unwrap_or_else(|_| {
        r#"{"value":null,"error":{"kind":"HostFailure","message":"session encode failure"},"message":"","refreshHints":[]}"#
            .to_string()
    })
}

/// Map the host response's `Debug`-formatted refresh-hint strings back to typed
/// [`EditorRefreshHint`]s (the inverse of the `format!("{hint:?}")` the host
/// applies when stringifying hints). Unknown strings are dropped. The live shell
/// uses these to repaint the affected panels and reflect `World` edits into the
/// viewport; the headless CLI ignores them.
pub fn parse_refresh_hints(hints: &[String]) -> Vec<EditorRefreshHint> {
    hints
        .iter()
        .filter_map(|hint| match hint.as_str() {
            "World" => Some(EditorRefreshHint::World),
            "Assets" => Some(EditorRefreshHint::Assets),
            "Inspector" => Some(EditorRefreshHint::Inspector),
            "Console" => Some(EditorRefreshHint::Console),
            "History" => Some(EditorRefreshHint::History),
            "Project" => Some(EditorRefreshHint::Project),
            "Jobs" => Some(EditorRefreshHint::Jobs),
            _ => None,
        })
        .collect()
}

/// Result of dispatching one request line: the encoded response line plus the
/// typed refresh hints the caller may act on.
pub struct SessionLineOutcome {
    /// The compact JSON response line (no trailing newline).
    pub json: String,
    /// The typed refresh hints from the dispatched command (empty on parse error).
    pub hints: Vec<EditorRefreshHint>,
}

/// Parse, dispatch, and encode one request line against a long-lived host. A parse
/// error becomes an error response rather than propagating, so a session loop can
/// keep going. Never panics on malformed input.
pub fn dispatch_session_line(host: &mut EditorHost, line: &str) -> SessionLineOutcome {
    let (value, hints) = match build_session_request(line) {
        Ok(request) => {
            let response = host.dispatch(request);
            let hints = parse_refresh_hints(&response.refresh_hints);
            (response_to_json(response), hints)
        }
        Err(message) => (session_error_value(&message), Vec::new()),
    };
    let json = serde_json::to_string(&value)
        .unwrap_or_else(|err| session_error_json(&format!("failed to encode response: {err}")));
    SessionLineOutcome { json, hints }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_session_request_rejects_bad_shapes() {
        assert!(build_session_request("[]").is_err());
        assert!(build_session_request(r#"{"api":42}"#).is_err());
        assert!(build_session_request(r#"{"protocolVersion":1,"arguments":{}}"#).is_err());
        assert!(
            build_session_request(r#"{"protocolVersion":1,"api":"X","arguments":[]}"#).is_err()
        );
        let unsupported_version = format!(r#"{{"protocolVersion":{},"api":"X"}}"#, u64::MAX);
        assert!(build_session_request(&unsupported_version).is_err());
        assert!(build_session_request(r#"{"api":"X"}"#).is_err());

        let request = build_session_request(
            r#"{"protocolVersion":1,"api":"X","arguments":{"name":"n"},"command":true}"#,
        )
        .unwrap();
        assert_eq!(request.protocol_version, EDITOR_PROTOCOL_V1);
        assert_eq!(request.api, "X");
        assert!(!request.expects_result);
        assert_eq!(
            request.arguments.get("name"),
            Some(&EditorHostValue::String("n".to_string()))
        );
    }

    #[test]
    fn parse_refresh_hints_maps_debug_names_and_drops_unknown() {
        let hints = parse_refresh_hints(&[
            "World".to_string(),
            "Inspector".to_string(),
            "Nonsense".to_string(),
        ]);
        assert_eq!(
            hints,
            vec![EditorRefreshHint::World, EditorRefreshHint::Inspector]
        );
    }

    #[test]
    fn parse_refresh_hints_round_trips_every_variant() {
        // Each variant's `Debug` string must map back to itself; this guards the
        // mapping against a new `EditorRefreshHint` variant being forgotten here.
        for hint in [
            EditorRefreshHint::World,
            EditorRefreshHint::Assets,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
            EditorRefreshHint::Project,
            EditorRefreshHint::Jobs,
        ] {
            let debug = format!("{hint:?}");
            assert_eq!(parse_refresh_hints(&[debug.clone()]), vec![hint], "{debug}");
        }
    }

    #[test]
    fn json_host_value_round_trips() {
        let value = json!({ "a": 1, "b": [true, "x", 2.5], "c": null });
        let back = host_value_to_json(json_to_host_value(value.clone()));
        assert_eq!(back, value);
    }
}
