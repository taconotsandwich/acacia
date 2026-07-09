//! Session replay log: a versioned JSON-lines record of request/response pairs
//! dispatched against a host, and the ability to replay that record against a
//! fresh host to verify the responses still match byte-for-byte (module-up to
//! JSON-equivalence). Used to catch behavior regressions across a session.

use serde_json::{json, Value};

use crate::host::{EditorHost, EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION};

use super::{dispatch_session_line, SessionLineOutcome};

pub const SESSION_LOG_FORMAT_VERSION: u64 = 1;
pub const DEFAULT_REPLAY_MAX_STEPS: usize = 10_000;
pub const DEFAULT_REPLAY_MAX_PAYLOAD_BYTES: usize = 1_048_576;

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
#[path = "replay/tests.rs"]
mod tests;
