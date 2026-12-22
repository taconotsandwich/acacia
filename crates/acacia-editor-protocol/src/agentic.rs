use acacia_scripting_tools::{AgenticCall, AgenticError, empty_arguments};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod catalog;
pub use catalog::route_descriptor;

pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_BATCH: usize = 128;
pub const DEFAULT_LIST_LIMIT: usize = 100;
pub const MAX_LIST_LIMIT: usize = 500;
pub const MIN_RUN_MAX_BYTES: usize = 1024;
pub const DEFAULT_RUN_MAX_BYTES: usize = 65_536;
pub const MAX_RUN_MAX_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_OBSERVE_LIMIT: usize = 64;
pub const MAX_OBSERVE_LIMIT: usize = 128;
pub const MAX_OBSERVE_WAIT_MS: u64 = 30_000;
pub const SESSIONS_DIR: &str = ".acacia/editor/sessions";

pub fn sessions_dir(project: &std::path::Path) -> std::path::PathBuf {
    project.join(SESSIONS_DIR)
}

pub fn session_record_path(project: &std::path::Path, session: &str) -> std::path::PathBuf {
    sessions_dir(project).join(format!("{session}.json"))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionRegistration {
    pub session: String,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default)]
    pub project: Option<std::path::PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<std::path::PathBuf>,
}

pub struct AgenticToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

pub fn editor_tool_definitions() -> [AgenticToolDefinition; 3] {
    let call = serde_json::json!({
        "type": "object",
        "properties": {
            "operation": {"type": "string", "description": "Loaded operation name from editor.list."},
            "args": {"type": "object", "description": "Typed operation arguments."}
        },
        "required": ["operation"],
        "additionalProperties": false
    });
    let list_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "query": {"type": "string", "description": "Search name and description."},
            "operation": {"type": "string", "description": "Exact operation to describe."},
            "schema": {"type": "boolean", "description": "Include schemas; defaults to false."},
            "offset": {"type": "integer", "minimum": 0, "description": "Offset from nextOffset."},
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIST_LIMIT,
                "description": format!("Maximum descriptors, default {DEFAULT_LIST_LIMIT}.")
            }
        },
        "additionalProperties": false
    });
    let run_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "operation": {"type": "string", "description": "Loaded operation name."},
            "args": {"type": "object", "description": "Typed arguments."},
            "batch": {
                "type": "array",
                "items": call,
                "minItems": 1,
                "maxItems": MAX_BATCH,
                "description": "Sequential calls instead of operation and args."
            },
            "maxBytes": {
                "type": "integer",
                "minimum": MIN_RUN_MAX_BYTES,
                "maximum": MAX_RUN_MAX_BYTES,
                "description": format!(
                    "Text budget, default {DEFAULT_RUN_MAX_BYTES} bytes; images have a separate 8 MiB allowance."
                )
            },
            "atomic": {
                "type": "boolean",
                "description": concat!(
                    "Run every step in one tick as one undo step, and take them all back if one fails. ",
                    "Jobs, tools that await and operations that cannot be undone are refused."
                )
            },
            "expectRevision": {
                "type": "integer",
                "minimum": 0,
                "description": concat!(
                    "Start only if the world is at this revision, the one session.status and world.changed report; ",
                    "otherwise fail with code conflict."
                )
            }
        },
        "oneOf": [
            {"required": ["operation"], "not": {"required": ["batch"]}},
            {"required": ["batch"], "not": {"anyOf": [{"required": ["operation"]}, {"required": ["args"]}]}}
        ],
        "additionalProperties": false
    });
    let observe_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "jobId": {
                "type": "string",
                "description": concat!(
                    "Session-qualified invocation ID returned by editor.run; ",
                    "terminal results are retained within bounded session history."
                )
            },
            "topic": {"type": "string", "description": "Exact event topic, or * for all events."},
            "cursor": {"type": "string", "description": "Cursor from the previous page."},
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_OBSERVE_LIMIT,
                "description": format!("Maximum events, default {DEFAULT_OBSERVE_LIMIT}.")
            },
            "waitMs": {
                "type": "integer",
                "minimum": 0,
                "maximum": MAX_OBSERVE_WAIT_MS,
                "description": "Wait up to this many milliseconds for events."
            }
        },
        "additionalProperties": false
    });
    [
        AgenticToolDefinition {
            name: "editor.list",
            description: concat!(
                "Search the selected host's loaded operations. Request one operation with schema=true ",
                "for typed inputs and outputs. Results are paginated and include registryFingerprint."
            ),
            schema: list_schema,
        },
        AgenticToolDefinition {
            name: "editor.run",
            description: concat!(
                "Submit one operation or an ordered batch and return its jobId immediately. Observe that job ",
                "until its status is terminal: succeeded, failed, cancelled, abandoned or interrupted. ",
                "jobs.cancel, jobs.artifact and session.status answer at once instead. Batches await each step ",
                "and stop on the first failure; previous edits remain applied unless atomic is set. A truncated ",
                "result names an artifact to read with jobs.artifact; never replay an edit with an uncertain outcome."
            ),
            schema: run_schema,
        },
        AgenticToolDefinition {
            name: "editor.observe",
            description: concat!(
                "Read bounded session events. Carry cursor forward; gap=true means events were evicted. ",
                "A cursor from another session is rejected. Pass jobId to read retained status and results, ",
                "including after reconnecting or after the session has ended. Cancel through editor.run with ",
                "operation jobs.cancel."
            ),
            schema: observe_schema,
        },
    ]
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListArguments {
    pub query: Option<String>,
    pub operation: Option<String>,
    #[serde(default)]
    pub schema: bool,
    #[serde(default)]
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunArguments {
    pub operation: Option<String>,
    pub args: Option<Value>,
    pub batch: Option<Vec<AgenticCall>>,
    pub max_bytes: Option<usize>,
    /// Run every step in one tick as one undo step, and take them all back if
    /// one fails.
    #[serde(default)]
    pub atomic: bool,
    /// Start only if the world is at this revision, the one `world.changed`
    /// reports, so an edit based on an old read cannot land on newer work.
    pub expect_revision: Option<u64>,
    /// Refuse anything but queries. A server sends this for a caller it gave
    /// read-only access, so the session decides by each tool's own kind.
    #[serde(default)]
    pub read_only: bool,
}

impl RunArguments {
    pub fn calls(self) -> Result<Vec<AgenticCall>, AgenticError> {
        let calls = match (self.operation, self.args, self.batch) {
            (Some(operation), args, None) => vec![AgenticCall {
                operation,
                args: args.unwrap_or_else(empty_arguments),
            }],
            (None, None, Some(batch)) if !batch.is_empty() && batch.len() <= MAX_BATCH => batch,
            _ => {
                return Err(AgenticError::new(
                    "invalid_arguments",
                    "Supply operation with args, or a batch of 1–128 calls",
                ));
            }
        };
        if calls.iter().any(|call| !call.args.is_object()) {
            return Err(AgenticError::new(
                "invalid_arguments",
                "Each call's args must be an object",
            ));
        }
        Ok(calls)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObserveArguments {
    pub job_id: Option<String>,
    pub topic: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
    pub wait_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AgenticJobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// Cancelled, but it ignored that past its grace period. Its work may still
    /// be running; the session no longer waits for it.
    Abandoned,
    /// Its session ended before it did. Nothing resumes it, so the edits it made
    /// are all it will ever make; check them before running it again.
    Interrupted,
}

impl AgenticJobStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::Abandoned | Self::Interrupted
        )
    }

    /// The status of the job an observed page carries, when it carries one.
    pub fn of_page(page: &Value) -> Option<Self> {
        Self::deserialize(&page["job"]["status"]).ok()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgenticJob {
    pub job_id: String,
    pub status: AgenticJobStatus,
    pub cancellation_requested: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default)]
    pub queued_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
}

pub fn request(api: &str, arguments: Value) -> Result<crate::EditorHostRequest, serde_json::Error> {
    let arguments = serde_json::from_value(arguments)?;
    Ok(crate::EditorHostRequest {
        api: api.into(),
        arguments,
        target: None,
    })
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionTarget {
    pub session: String,
    pub mode: String,
    pub project: Option<std::path::PathBuf>,
}

#[cfg(test)]
#[path = "tests/agentic.rs"]
mod tests;
