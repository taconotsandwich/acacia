//! Shared line-delimited JSON-RPC codec for the editor host session protocol.
//!
//! One request per line in the friendly shape
//! `{"api": "<route>", "arguments": { .. }, "command": <bool>}` (`arguments` and
//! `command` optional), answered with one compact response line in the plain
//! value shape `{"value", "error", "message", "refreshHints"}`. The headless CLI
//! session (`acacia editor session`) and the live shell control socket both speak
//! this codec, so an agent's requests are wire-compatible across the two.
//!
//! This module is the single home of the encode/decode helpers so neither the CLI
//! nor the shell hand-rolls its own (drifting) copy.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::host::{
    EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue, EDITOR_PROTOCOL_VERSION,
    EDITOR_ROUTE_SCHEMA_VERSION,
};
use crate::service::EditorRefreshHint;

pub const SESSION_LOG_FORMAT_VERSION: u64 = 1;
pub const DEFAULT_REPLAY_MAX_STEPS: usize = 10_000;
pub const DEFAULT_REPLAY_MAX_PAYLOAD_BYTES: usize = 1_048_576;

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
/// object with a required string `api`, an optional boolean `command` (default
/// `false`, i.e. a value request), and an optional `arguments` object. A bad
/// shape yields an `Err(message)` the caller can turn into an error response
/// rather than propagating, so a session loop can keep going.
pub fn build_session_request(line: &str) -> Result<EditorHostRequest, String> {
    let parsed = serde_json::from_str::<Value>(line)
        .map_err(|err| format!("invalid request JSON: {err}"))?;
    let Value::Object(mut fields) = parsed else {
        return Err("request must be a JSON object".to_string());
    };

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionReplayEntry {
    pub step: u64,
    pub request: String,
    pub response: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionReplayLog {
    pub format_version: u64,
    pub protocol_version: String,
    pub route_schema_version: u64,
    pub entries: Vec<SessionReplayEntry>,
}

impl SessionReplayLog {
    pub fn new() -> Self {
        Self {
            format_version: SESSION_LOG_FORMAT_VERSION,
            protocol_version: EDITOR_PROTOCOL_VERSION.to_string(),
            route_schema_version: EDITOR_ROUTE_SCHEMA_VERSION,
            entries: Vec::new(),
        }
    }

    pub fn push(&mut self, step: u64, request: impl Into<String>, response: impl Into<String>) {
        self.entries.push(SessionReplayEntry {
            step,
            request: request.into(),
            response: response.into(),
        });
    }

    pub fn to_json_lines(&self) -> Result<String, String> {
        let mut lines = Vec::with_capacity(self.entries.len() + 1);
        lines.push(
            serde_json::to_string(&json!({
                "type": "header",
                "formatVersion": self.format_version,
                "protocolVersion": self.protocol_version,
                "routeSchemaVersion": self.route_schema_version,
            }))
            .map_err(|err| err.to_string())?,
        );
        for entry in &self.entries {
            lines.push(
                serde_json::to_string(&json!({
                    "type": "entry",
                    "step": entry.step,
                    "request": entry.request,
                    "response": entry.response,
                }))
                .map_err(|err| err.to_string())?,
            );
        }
        Ok(lines.join("\n"))
    }

    pub fn from_json_lines(input: &str) -> Result<Self, String> {
        let mut lines = input.lines().filter(|line| !line.trim().is_empty());
        let Some(header_line) = lines.next() else {
            return Err("session replay log is empty".to_string());
        };
        let header = serde_json::from_str::<Value>(header_line)
            .map_err(|err| format!("invalid session replay header JSON: {err}"))?;
        if header.get("type").and_then(Value::as_str) != Some("header") {
            return Err("session replay log must start with a header record".to_string());
        }
        let format_version = header
            .get("formatVersion")
            .and_then(Value::as_u64)
            .ok_or("session replay header is missing formatVersion")?;
        let protocol_version = header
            .get("protocolVersion")
            .and_then(Value::as_str)
            .ok_or("session replay header is missing protocolVersion")?
            .to_string();
        let route_schema_version = header
            .get("routeSchemaVersion")
            .and_then(Value::as_u64)
            .ok_or("session replay header is missing routeSchemaVersion")?;

        let mut entries = Vec::new();
        for line in lines {
            let value = serde_json::from_str::<Value>(line)
                .map_err(|err| format!("invalid session replay entry JSON: {err}"))?;
            if value.get("type").and_then(Value::as_str) != Some("entry") {
                return Err(
                    "session replay log contains a non-entry record after header".to_string(),
                );
            }
            let step = value
                .get("step")
                .and_then(Value::as_u64)
                .ok_or("session replay entry is missing step")?;
            let request = value
                .get("request")
                .and_then(Value::as_str)
                .ok_or("session replay entry is missing request")?
                .to_string();
            let response = value
                .get("response")
                .and_then(Value::as_str)
                .ok_or("session replay entry is missing response")?
                .to_string();
            entries.push(SessionReplayEntry {
                step,
                request,
                response,
            });
        }

        Ok(Self {
            format_version,
            protocol_version,
            route_schema_version,
            entries,
        })
    }
}

impl Default for SessionReplayLog {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionReplayOptions {
    pub max_steps: usize,
    pub max_payload_bytes: usize,
    pub strict_responses: bool,
}

impl Default for SessionReplayOptions {
    fn default() -> Self {
        Self {
            max_steps: DEFAULT_REPLAY_MAX_STEPS,
            max_payload_bytes: DEFAULT_REPLAY_MAX_PAYLOAD_BYTES,
            strict_responses: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionReplayMismatch {
    pub step: u64,
    pub request: String,
    pub expected: String,
    pub actual: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionReplayReport {
    pub replayed_steps: usize,
    pub mismatches: Vec<SessionReplayMismatch>,
}

pub fn record_session_line(
    host: &mut EditorHost,
    line: &str,
    step: u64,
    log: &mut SessionReplayLog,
) -> SessionLineOutcome {
    let outcome = dispatch_session_line(host, line);
    log.push(step, line.trim().to_string(), outcome.json.clone());
    outcome
}

pub fn replay_session_log(
    host: &mut EditorHost,
    log: &SessionReplayLog,
    options: &SessionReplayOptions,
) -> Result<SessionReplayReport, String> {
    if log.format_version != SESSION_LOG_FORMAT_VERSION {
        return Err(format!(
            "unsupported session replay log format {}; expected {}",
            log.format_version, SESSION_LOG_FORMAT_VERSION
        ));
    }
    if log.protocol_version != EDITOR_PROTOCOL_VERSION {
        return Err(format!(
            "session replay protocol version {} does not match current {}",
            log.protocol_version, EDITOR_PROTOCOL_VERSION
        ));
    }
    if log.route_schema_version != EDITOR_ROUTE_SCHEMA_VERSION {
        return Err(format!(
            "session replay route schema version {} does not match current {}",
            log.route_schema_version, EDITOR_ROUTE_SCHEMA_VERSION
        ));
    }
    if log.entries.len() > options.max_steps {
        return Err(format!(
            "session replay log has {} steps, max is {}",
            log.entries.len(),
            options.max_steps
        ));
    }

    let mut mismatches = Vec::new();
    for (expected_step, entry) in log.entries.iter().enumerate() {
        let expected_step = expected_step as u64;
        if entry.step != expected_step {
            return Err(format!(
                "session replay step {} is out of order; expected {}",
                entry.step, expected_step
            ));
        }
        let payload_bytes = entry.request.len() + entry.response.len();
        if payload_bytes > options.max_payload_bytes {
            return Err(format!(
                "session replay step {} has {} payload bytes, max is {}",
                entry.step, payload_bytes, options.max_payload_bytes
            ));
        }
        let actual = dispatch_session_line(host, &entry.request).json;
        if !json_lines_equivalent(&entry.response, &actual) {
            mismatches.push(SessionReplayMismatch {
                step: entry.step,
                request: entry.request.clone(),
                expected: entry.response.clone(),
                actual,
            });
        }
    }

    Ok(SessionReplayReport {
        replayed_steps: log.entries.len(),
        mismatches,
    })
}

fn json_lines_equivalent(left: &str, right: &str) -> bool {
    match (
        serde_json::from_str::<Value>(left),
        serde_json::from_str::<Value>(right),
    ) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_session_request_rejects_bad_shapes() {
        assert!(build_session_request("[]").is_err());
        assert!(build_session_request(r#"{"api":42}"#).is_err());
        assert!(build_session_request(r#"{"arguments":{}}"#).is_err());
        assert!(build_session_request(r#"{"api":"X","arguments":[]}"#).is_err());

        let request =
            build_session_request(r#"{"api":"X","arguments":{"name":"n"},"command":true}"#)
                .unwrap();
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

    #[test]
    fn session_log_records_and_replays_exact_responses() {
        let mut host = EditorHost::new();
        let mut log = SessionReplayLog::new();
        let outcome = record_session_line(
            &mut host,
            r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
            0,
            &mut log,
        );
        assert!(serde_json::from_str::<Value>(&outcome.json).unwrap()["error"].is_null());

        let encoded = log.to_json_lines().unwrap();
        let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
        let report = replay_session_log(
            &mut EditorHost::new(),
            &decoded,
            &SessionReplayOptions::default(),
        )
        .unwrap();
        assert_eq!(report.replayed_steps, 1);
        assert!(report.mismatches.is_empty());
    }

    #[test]
    fn session_log_records_malformed_lines_and_replays_them() {
        let mut host = EditorHost::new();
        let mut log = SessionReplayLog::new();
        record_session_line(&mut host, "not json", 0, &mut log);

        let report = replay_session_log(
            &mut EditorHost::new(),
            &log,
            &SessionReplayOptions::default(),
        )
        .unwrap();
        assert_eq!(report.replayed_steps, 1);
        assert!(report.mismatches.is_empty());
    }

    #[test]
    fn session_replay_detects_response_mismatches() {
        let mut log = SessionReplayLog::new();
        log.push(
            0,
            r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
            r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
        );

        let report = replay_session_log(
            &mut EditorHost::new(),
            &log,
            &SessionReplayOptions::default(),
        )
        .unwrap();
        assert_eq!(report.mismatches.len(), 1);
        assert_eq!(report.mismatches[0].step, 0);
    }

    #[test]
    fn session_replay_enforces_step_and_payload_limits() {
        let mut log = SessionReplayLog::new();
        log.push(0, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");
        log.push(1, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");

        let too_few_steps = SessionReplayOptions {
            max_steps: 1,
            ..SessionReplayOptions::default()
        };
        assert!(replay_session_log(&mut EditorHost::new(), &log, &too_few_steps).is_err());

        let too_small_payload = SessionReplayOptions {
            max_payload_bytes: 2,
            strict_responses: false,
            ..SessionReplayOptions::default()
        };
        assert!(replay_session_log(&mut EditorHost::new(), &log, &too_small_payload).is_err());
    }

    #[test]
    fn session_replay_rejects_version_mismatches() {
        let mut format_log = SessionReplayLog::new();
        format_log.format_version = SESSION_LOG_FORMAT_VERSION + 1;
        assert!(replay_session_log(
            &mut EditorHost::new(),
            &format_log,
            &SessionReplayOptions::default()
        )
        .unwrap_err()
        .contains("unsupported session replay log format"));

        let mut protocol_log = SessionReplayLog::new();
        protocol_log.protocol_version = "1900-01-01".to_string();
        assert!(replay_session_log(
            &mut EditorHost::new(),
            &protocol_log,
            &SessionReplayOptions::default()
        )
        .unwrap_err()
        .contains("protocol version"));

        let mut schema_log = SessionReplayLog::new();
        schema_log.route_schema_version = EDITOR_ROUTE_SCHEMA_VERSION + 1;
        assert!(replay_session_log(
            &mut EditorHost::new(),
            &schema_log,
            &SessionReplayOptions::default()
        )
        .unwrap_err()
        .contains("route schema version"));
    }

    #[test]
    fn session_replay_rejects_corrupt_or_truncated_logs() {
        assert!(SessionReplayLog::from_json_lines("")
            .unwrap_err()
            .contains("empty"));
        assert!(SessionReplayLog::from_json_lines(r#"{"type":"entry"}"#)
            .unwrap_err()
            .contains("must start with a header"));
        assert!(SessionReplayLog::from_json_lines("not json")
            .unwrap_err()
            .contains("invalid session replay header JSON"));
        assert!(SessionReplayLog::from_json_lines(
            r#"{"type":"header","formatVersion":1,"protocolVersion":"2026-06-18","routeSchemaVersion":1}
{"type":"entry","step":0,"request":"{}"}"#
        )
        .unwrap_err()
        .contains("missing response"));
        assert!(SessionReplayLog::from_json_lines(
            r#"{"type":"header","formatVersion":1,"protocolVersion":"2026-06-18","routeSchemaVersion":1}
{"type":"footer"}"#
        )
        .unwrap_err()
        .contains("non-entry record"));
    }

    #[test]
    fn session_replay_rejects_out_of_order_steps() {
        let mut log = SessionReplayLog::new();
        log.push(0, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");
        log.push(9, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");

        let error = replay_session_log(
            &mut EditorHost::new(),
            &log,
            &SessionReplayOptions::default(),
        )
        .unwrap_err();
        assert!(error.contains("out of order"));
    }

    #[test]
    fn non_strict_session_replay_still_reports_mismatches() {
        let mut log = SessionReplayLog::new();
        log.push(
            0,
            r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
            r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
        );

        let report = replay_session_log(
            &mut EditorHost::new(),
            &log,
            &SessionReplayOptions {
                strict_responses: false,
                ..SessionReplayOptions::default()
            },
        )
        .unwrap();

        assert_eq!(report.replayed_steps, 1);
        assert_eq!(report.mismatches.len(), 1);
    }
}
