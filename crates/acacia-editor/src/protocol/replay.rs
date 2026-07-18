//! Session replay log: a versioned JSON-lines record of request/response pairs
//! dispatched against a host, and the ability to replay that record against a
//! fresh host to verify the responses still match byte-for-byte (module-up to
//! JSON-equivalence). Used to catch behavior regressions across a session.

use serde_json::Value;

use crate::host::{EditorHost, EDITOR_PROTOCOL_V1, EDITOR_ROUTE_SCHEMA_V1};

use super::{dispatch_session_line, SessionLineOutcome};

pub const SESSION_LOG_FORMAT_V1: u64 = 1;
pub const DEFAULT_REPLAY_MAX_STEPS: usize = 10_000;
pub const DEFAULT_REPLAY_MAX_PAYLOAD_BYTES: usize = 1_048_576;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum SessionReplayRecordV1 {
    Header {
        #[serde(rename = "formatVersion")]
        format_version: u64,
        #[serde(rename = "protocolVersion")]
        protocol_version: u64,
        #[serde(rename = "routeSchemaVersion")]
        route_schema_version: u64,
    },
    Entry {
        step: u64,
        request: String,
        response: String,
    },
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
    pub protocol_version: u64,
    pub route_schema_version: u64,
    pub entries: Vec<SessionReplayEntry>,
}

impl SessionReplayLog {
    pub fn new() -> Self {
        Self {
            format_version: SESSION_LOG_FORMAT_V1,
            protocol_version: EDITOR_PROTOCOL_V1,
            route_schema_version: EDITOR_ROUTE_SCHEMA_V1,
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
        self.validate_v1_contract()?;
        let mut lines = Vec::with_capacity(self.entries.len() + 1);
        lines.push(
            serde_json::to_string(&SessionReplayRecordV1::Header {
                format_version: self.format_version,
                protocol_version: self.protocol_version,
                route_schema_version: self.route_schema_version,
            })
            .map_err(|err| err.to_string())?,
        );
        for entry in &self.entries {
            lines.push(
                serde_json::to_string(&SessionReplayRecordV1::Entry {
                    step: entry.step,
                    request: entry.request.clone(),
                    response: entry.response.clone(),
                })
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
        let header = serde_json::from_str::<SessionReplayRecordV1>(header_line)
            .map_err(|err| format!("invalid session replay header JSON: {err}"))?;
        let SessionReplayRecordV1::Header {
            format_version,
            protocol_version,
            route_schema_version,
        } = header
        else {
            return Err("session replay log must start with a header record".to_string());
        };

        let mut entries = Vec::new();
        for line in lines {
            let record = serde_json::from_str::<SessionReplayRecordV1>(line)
                .map_err(|err| format!("invalid session replay entry JSON: {err}"))?;
            let SessionReplayRecordV1::Entry {
                step,
                request,
                response,
            } = record
            else {
                return Err(
                    "session replay log contains a non-entry record after header".to_string(),
                );
            };
            entries.push(SessionReplayEntry {
                step,
                request,
                response,
            });
        }

        let log = Self {
            format_version,
            protocol_version,
            route_schema_version,
            entries,
        };
        log.validate_v1_contract()?;
        Ok(log)
    }

    fn validate_v1_contract(&self) -> Result<(), String> {
        if self.format_version != SESSION_LOG_FORMAT_V1 {
            return Err(format!(
                "unsupported session replay log format {}; expected v1",
                self.format_version
            ));
        }
        if self.protocol_version != EDITOR_PROTOCOL_V1 {
            return Err(format!(
                "session replay protocol version {} does not match v1",
                self.protocol_version
            ));
        }
        if self.route_schema_version != EDITOR_ROUTE_SCHEMA_V1 {
            return Err(format!(
                "session replay route schema version {} does not match v1",
                self.route_schema_version
            ));
        }
        for (expected_step, entry) in self.entries.iter().enumerate() {
            let expected_step = expected_step as u64;
            if entry.step != expected_step {
                return Err(format!(
                    "session replay step {} is out of order; expected {}",
                    entry.step, expected_step
                ));
            }
        }
        Ok(())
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
    log.validate_v1_contract()?;
    if log.entries.len() > options.max_steps {
        return Err(format!(
            "session replay log has {} steps, max is {}",
            log.entries.len(),
            options.max_steps
        ));
    }

    let mut mismatches = Vec::new();
    for entry in &log.entries {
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
