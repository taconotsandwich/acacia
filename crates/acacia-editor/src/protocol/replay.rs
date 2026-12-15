//! Session replay log: a versioned JSON-lines record of request/response pairs
//! dispatched against a host, and the ability to replay that record against a
//! fresh host to verify the responses still match byte-for-byte (module-up to
//! JSON-equivalence). Used to catch behavior regressions across a session.

use serde_json::Value;

use crate::{host::EditorHost, session::EditorSession};

use super::{SessionLineOutcome, dispatch_session_line};

pub const SESSION_LOG_FORMAT_VERSION: u64 = 0;
pub const DEFAULT_REPLAY_MAX_STEPS: usize = 10_000;
pub const DEFAULT_REPLAY_MAX_PAYLOAD_BYTES: usize = 1_048_576;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum SessionReplayRecord {
    Header {
        #[serde(rename = "formatVersion")]
        format_version: u64,
    },
    Entry {
        step: u64,
        request: String,
        response: String,
    },
}

/// Failure serializing, parsing, validating, or replaying a session replay log.
#[derive(Debug, thiserror::Error)]
pub enum SessionReplayError {
    #[error("{0}")]
    Serialize(#[from] serde_json::Error),
    #[error("session replay log is empty")]
    EmptyLog,
    #[error("invalid session replay header JSON: {0}")]
    InvalidHeaderJson(#[source] serde_json::Error),
    #[error("session replay log must start with a header record")]
    MissingHeader,
    #[error("invalid session replay entry JSON: {0}")]
    InvalidEntryJson(#[source] serde_json::Error),
    #[error("session replay log contains a non-entry record after header")]
    NonEntryAfterHeader,
    #[error("session replay log: unsupported version {actual}; expected {expected}")]
    UnsupportedVersion { actual: u64, expected: u64 },
    #[error("session replay step {actual} is out of order; expected {expected}")]
    StepOutOfOrder { actual: u64, expected: u64 },
    #[error("session replay log has {actual} steps, max is {max}")]
    TooManySteps { actual: usize, max: usize },
    #[error("session replay step {step} has {bytes} payload bytes, max is {max}")]
    PayloadTooLarge { step: u64, bytes: usize, max: usize },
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
    pub entries: Vec<SessionReplayEntry>,
}

impl SessionReplayLog {
    pub fn new() -> Self {
        Self {
            format_version: SESSION_LOG_FORMAT_VERSION,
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

    pub fn to_json_lines(&self) -> Result<String, SessionReplayError> {
        self.validate_contract()?;
        let mut lines = Vec::with_capacity(self.entries.len() + 1);
        lines.push(serde_json::to_string(&SessionReplayRecord::Header {
            format_version: self.format_version,
        })?);
        for entry in &self.entries {
            lines.push(serde_json::to_string(&SessionReplayRecord::Entry {
                step: entry.step,
                request: entry.request.clone(),
                response: entry.response.clone(),
            })?);
        }
        Ok(lines.join("\n"))
    }

    pub fn from_json_lines(input: &str) -> Result<Self, SessionReplayError> {
        let mut lines = input.lines().filter(|line| !line.trim().is_empty());
        let Some(header_line) = lines.next() else {
            return Err(SessionReplayError::EmptyLog);
        };
        let header = serde_json::from_str::<SessionReplayRecord>(header_line)
            .map_err(SessionReplayError::InvalidHeaderJson)?;
        let SessionReplayRecord::Header { format_version } = header else {
            return Err(SessionReplayError::MissingHeader);
        };

        let mut entries = Vec::new();
        for line in lines {
            let record =
                serde_json::from_str::<SessionReplayRecord>(line).map_err(SessionReplayError::InvalidEntryJson)?;
            let SessionReplayRecord::Entry {
                step,
                request,
                response,
            } = record
            else {
                return Err(SessionReplayError::NonEntryAfterHeader);
            };
            entries.push(SessionReplayEntry {
                step,
                request,
                response,
            });
        }

        let log = Self {
            format_version,
            entries,
        };
        log.validate_contract()?;
        Ok(log)
    }

    fn validate_contract(&self) -> Result<(), SessionReplayError> {
        if self.format_version != SESSION_LOG_FORMAT_VERSION {
            return Err(SessionReplayError::UnsupportedVersion {
                actual: self.format_version,
                expected: SESSION_LOG_FORMAT_VERSION,
            });
        }
        for (expected_step, entry) in self.entries.iter().enumerate() {
            let expected_step = expected_step as u64;
            if entry.step != expected_step {
                return Err(SessionReplayError::StepOutOfOrder {
                    actual: entry.step,
                    expected: expected_step,
                });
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
    host: &EditorHost,
    session: &mut EditorSession,
    line: &str,
    step: u64,
    log: &mut SessionReplayLog,
) -> SessionLineOutcome {
    let outcome = dispatch_session_line(host, session, line);
    log.push(step, line.trim().to_string(), outcome.json.clone());
    outcome
}

pub fn replay_session_log(
    host: &EditorHost,
    session: &mut EditorSession,
    log: &SessionReplayLog,
    options: &SessionReplayOptions,
) -> Result<SessionReplayReport, SessionReplayError> {
    log.validate_contract()?;
    if log.entries.len() > options.max_steps {
        return Err(SessionReplayError::TooManySteps {
            actual: log.entries.len(),
            max: options.max_steps,
        });
    }

    let mut mismatches = Vec::new();
    for entry in &log.entries {
        let payload_bytes = entry.request.len() + entry.response.len();
        if payload_bytes > options.max_payload_bytes {
            return Err(SessionReplayError::PayloadTooLarge {
                step: entry.step,
                bytes: payload_bytes,
                max: options.max_payload_bytes,
            });
        }
        let actual = dispatch_session_line(host, session, &entry.request).json;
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
#[path = "../tests/protocol/replay/mod.rs"]
mod tests;
