use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Observation, SourceLocation, TestDescriptor};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FailureKind {
    Assertion,
    Script,
    Setup,
    Teardown,
    Timeout,
    Canceled,
    Capability,
    Infrastructure,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TestFailure {
    pub kind: FailureKind,
    pub message: String,
    #[serde(default)]
    pub(crate) expected: Option<Box<Value>>,
    #[serde(default)]
    pub(crate) actual: Option<Box<Value>>,
    #[serde(default)]
    pub source: Option<SourceLocation>,
    #[serde(default)]
    pub frame: Option<u64>,
    #[serde(default)]
    pub fixed_tick: Option<u64>,
}

impl TestFailure {
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            expected: None,
            actual: None,
            source: None,
            frame: None,
            fixed_tick: None,
        }
    }

    #[track_caller]
    pub fn assertion(message: impl Into<String>) -> Self {
        let caller = std::panic::Location::caller();
        Self {
            source: Some(SourceLocation {
                file: caller.file().to_owned(),
                line: caller.line(),
            }),
            ..Self::new(FailureKind::Assertion, message)
        }
    }

    pub fn expected(&self) -> Option<String> {
        self.expected.as_deref().map(format_json_value)
    }

    pub fn actual(&self) -> Option<String> {
        self.actual.as_deref().map(format_json_value)
    }
}

fn format_json_value(value: &Value) -> String {
    value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string())
}

impl std::fmt::Display for TestFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TestFailure {}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestStatus {
    Running,
    Passed,
    Failed,
    Canceled,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TestResult {
    pub descriptor: TestDescriptor,
    pub status: TestStatus,
    pub frames: u64,
    pub fixed_ticks: u64,
    pub elapsed_ms: u64,
    pub failures: Vec<TestFailure>,
    pub observations: Vec<Observation>,
    #[serde(default)]
    pub measurements: Vec<crate::Measurement>,
    pub artifacts: Vec<String>,
    #[serde(default)]
    pub logs: Vec<TestLog>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TestLog {
    pub frame: u64,
    pub level: String,
    pub message: String,
}

impl TestResult {
    pub fn passed(&self) -> bool {
        self.status == TestStatus::Passed && self.failures.is_empty()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TestEvent {
    RunStarted {
        run_id: String,
    },
    RunFinished {
        run_id: String,
        status: TestStatus,
    },
    RunFailed {
        run_id: String,
        failure: TestFailure,
    },
    Discovered {
        descriptor: TestDescriptor,
    },
    Started {
        id: String,
    },
    Log {
        id: String,
        frame: u64,
        level: String,
        message: String,
    },
    Finished {
        result: TestResult,
    },
}
