use compact_str::CompactString;
use serde::{Deserialize, Serialize};

use acacia_core::Entity;

/// Severity level for log entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Verbose,
    Log,
    Warning,
    Error,
    Assert,
}

/// Where the log message originated.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum LogSource {
    Rust { module: String, file: String, line: u32 },
    CSharp { file: String, line: u32 },
    Engine,
}

/// A single log entry in the console.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub timestamp_ms: f64,
    /// Frame number recorded at the log's origin, or `None` when the producer
    /// has no frame context (such as [`crate::ConsoleTracingLayer`]).
    pub frame_number: Option<u64>,
    pub level: LogLevel,
    pub category: CompactString,
    pub message: CompactString,
    pub source: LogSource,
    pub stack_trace: Option<String>,
    pub context_entity: Option<Entity>,
}
