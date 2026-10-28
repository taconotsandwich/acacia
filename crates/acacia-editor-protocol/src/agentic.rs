use acacia_scripting_tools::{AgenticCall, AgenticError, empty_arguments};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod catalog;
pub use catalog::route_descriptor;

pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_BATCH: usize = 128;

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
}

pub fn request(api: &str, arguments: Value) -> Result<crate::EditorHostRequest, String> {
    let arguments = serde_json::from_value(arguments).map_err(|error| error.to_string())?;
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
