use crate::routes::api::{
    EDITOR_SESSION_CLOSE, EDITOR_SESSION_JOBS_CANCEL, EDITOR_SESSION_STATUS, PROJECT_JOBS_READ_ARTIFACT,
};
use acacia_scripting_tools::{AgenticCall, RouteDescriptor, RouteError, empty_arguments};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

mod answer;
mod catalog;
pub use answer::{Access, check_arguments, decode_arguments, refusal_of, response};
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

/// Which session an editor serves: the part of an [`EDITOR_SESSION_STATUS`]
/// answer that names it, with the socket a client reaches it on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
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

/// Who a `list` or `run` call speaks for.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Caller {
    /// A person's tool, the command line among them: every route is reachable.
    #[default]
    Client,
    /// An agent: only the routes marked `agent` are listed and run.
    #[cfg(feature = "acacia-agent")]
    Agent,
}

impl Caller {
    pub const fn is_client(&self) -> bool {
        matches!(self, Self::Client)
    }

    /// Whether this caller may list and run `route`.
    #[cfg(feature = "acacia-agent")]
    pub fn reaches(self, route: &RouteDescriptor) -> bool {
        match self {
            Self::Client => true,
            Self::Agent => route.agent,
        }
    }

    /// Whether this caller may list and run `route`: a build without the agent
    /// package has only clients.
    #[cfg(not(feature = "acacia-agent"))]
    pub fn reaches(self, _route: &RouteDescriptor) -> bool {
        true
    }
}

/// The refusal of an operation an agent caller does not reach.
pub fn not_for_agents(operation: &str) -> RouteError {
    RouteError::new(
        "not_for_agents",
        format!("{operation} is not available to an agent caller"),
    )
}

/// The refusal of an operation that is not a query, for a caller that may only read.
pub fn read_only_refusal(operation: &str) -> RouteError {
    RouteError::new(
        "read_only",
        format!("{operation} is not a query, and this caller may only read"),
    )
}

/// One tool as `list` shows it, with its schemas when `schema` is set.
pub fn listed_tool(tool: &RouteDescriptor, schema: bool) -> Value {
    if schema {
        serde_json::json!(tool)
    } else {
        serde_json::json!({"name":tool.name,"description":tool.description,"scope":tool.scope,"kind":tool.kind})
    }
}

/// The page of tools `args` select, in the order `tools` gives them: those the
/// caller reaches, named `operation` or matching `query`, from `offset`. The
/// caller keeps its own source of tools, and `missing` answers an `operation`
/// no tool has.
pub fn list_tools<T>(
    args: &ListArguments,
    tools: Vec<T>,
    descriptor: impl Fn(&T) -> &RouteDescriptor,
    missing: impl FnOnce(&str) -> RouteError,
) -> Result<Value, RouteError> {
    let limit = args.limit.unwrap_or(DEFAULT_LIST_LIMIT);
    if !(1..=MAX_LIST_LIMIT).contains(&limit) {
        return Err(RouteError::new(
            "invalid_arguments",
            format!("limit must be 1–{MAX_LIST_LIMIT}"),
        ));
    }
    let query = args.query.as_ref().map(|query| query.to_lowercase());
    let listed: Vec<_> = tools
        .into_iter()
        .filter(|tool| {
            let tool = descriptor(tool);
            args.caller.reaches(tool)
                && args.operation.as_ref().is_none_or(|name| name == &tool.name)
                && query.as_ref().is_none_or(|query| {
                    tool.name.to_lowercase().contains(query) || tool.description.to_lowercase().contains(query)
                })
        })
        .map(|tool| listed_tool(descriptor(&tool), args.schema))
        .collect();
    if let Some(operation) = &args.operation
        && listed.is_empty()
    {
        return Err(missing(operation));
    }
    let total = listed.len();
    let page: Vec<_> = listed.into_iter().skip(args.offset).take(limit).collect();
    let next = args.offset.saturating_add(page.len());
    Ok(serde_json::json!({
        "tools": page,
        "total": total,
        "nextOffset": (next < total).then_some(next),
        "registryFingerprint": crate::routes::registry_fingerprint(),
    }))
}

pub struct AgenticToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

static RUN_DESCRIPTION: LazyLock<String> = LazyLock::new(|| {
    format!(
        "Submit one operation or an ordered batch and return its jobId immediately. Observe that job \
         until its status is terminal: succeeded, failed, cancelled, abandoned or interrupted. \
         {EDITOR_SESSION_JOBS_CANCEL}, {PROJECT_JOBS_READ_ARTIFACT}, {EDITOR_SESSION_STATUS} and \
         {EDITOR_SESSION_CLOSE} answer at once instead. Batches await each step and stop on the first \
         failure; previous edits remain applied unless atomic is set. A truncated result names an artifact \
         to read with {PROJECT_JOBS_READ_ARTIFACT}; never replay an edit with an uncertain outcome."
    )
});

static OBSERVE_DESCRIPTION: LazyLock<String> = LazyLock::new(|| {
    format!(
        "Read bounded session events. Carry cursor forward; gap=true means events were evicted. \
         A cursor from another session is rejected. Pass jobId to read retained status and results, \
         including after reconnecting or after the session has ended. Cancel through the run tool with \
         operation {EDITOR_SESSION_JOBS_CANCEL}."
    )
});

pub fn editor_tool_definitions() -> [AgenticToolDefinition; 3] {
    let call = serde_json::json!({
        "type": "object",
        "properties": {
            "operation": {"type": "string", "description": "Loaded operation name from the list tool."},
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
                    "An atomic batch may call only session-scoped routes that are queries or that one undo ",
                    "takes back; jobs and tools that await are refused."
                )
            },
            "expectRevision": {
                "type": "integer",
                "minimum": 0,
                "description": format!(
                    "Start only if the world is at this revision, the one {EDITOR_SESSION_STATUS} and \
                     world.changed report; otherwise fail with code conflict."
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
                    "Session-qualified invocation ID returned by the run tool; ",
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
            name: "list",
            description: concat!(
                "Search the operations a call can reach. Request one operation with schema=true ",
                "for typed inputs and outputs. Results are paginated and include registryFingerprint."
            ),
            schema: list_schema,
        },
        AgenticToolDefinition {
            name: "run",
            description: &RUN_DESCRIPTION,
            schema: run_schema,
        },
        AgenticToolDefinition {
            name: "observe",
            description: &OBSERVE_DESCRIPTION,
            schema: observe_schema,
        },
    ]
}

/// Whether an argument has the value it takes when it is left out, so a call
/// passed on says what its caller said.
fn is_unset<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListArguments {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(default, skip_serializing_if = "is_unset")]
    pub schema: bool,
    #[serde(default, skip_serializing_if = "is_unset")]
    pub offset: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Caller::is_client")]
    pub caller: Caller,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunArguments {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch: Option<Vec<AgenticCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<usize>,
    /// Run every step in one tick as one undo step, and take them all back if
    /// one fails.
    #[serde(default, skip_serializing_if = "is_unset")]
    pub atomic: bool,
    /// Start only if the world is at this revision, the one `world.changed`
    /// reports, so an edit based on an old read cannot land on newer work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expect_revision: Option<u64>,
    /// Refuse anything but queries. A server sends this for a caller it gave
    /// read-only access, so the session decides by each tool's own kind.
    #[serde(default, skip_serializing_if = "is_unset")]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Caller::is_client")]
    pub caller: Caller,
}

impl RunArguments {
    /// The text budget of the result, once it is known to be in bounds.
    pub fn bounded_max_bytes(&self) -> Result<usize, RouteError> {
        let max_bytes = self.max_bytes.unwrap_or(DEFAULT_RUN_MAX_BYTES);
        if !(MIN_RUN_MAX_BYTES..=MAX_RUN_MAX_BYTES).contains(&max_bytes) {
            return Err(RouteError::new(
                "invalid_arguments",
                format!("maxBytes must be {MIN_RUN_MAX_BYTES}–{MAX_RUN_MAX_BYTES}"),
            ));
        }
        Ok(max_bytes)
    }

    pub fn calls(self) -> Result<Vec<AgenticCall>, RouteError> {
        let calls = match (self.operation, self.args, self.batch) {
            (Some(operation), args, None) => vec![AgenticCall {
                operation,
                args: args.unwrap_or_else(empty_arguments),
            }],
            (None, None, Some(batch)) if !batch.is_empty() && batch.len() <= MAX_BATCH => batch,
            _ => {
                return Err(RouteError::new(
                    "invalid_arguments",
                    "Supply operation with args, or a batch of 1–128 calls",
                ));
            }
        };
        if calls.iter().any(|call| !call.args.is_object()) {
            return Err(RouteError::new(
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u64>,
}

impl ObserveArguments {
    /// The number of events to return, once `limit` and `wait_ms` are known to be in bounds.
    pub fn bounded_limit(&self) -> Result<usize, RouteError> {
        let limit = self.limit.unwrap_or(DEFAULT_OBSERVE_LIMIT);
        if !(1..=MAX_OBSERVE_LIMIT).contains(&limit) || self.wait_ms.unwrap_or(0) > MAX_OBSERVE_WAIT_MS {
            return Err(RouteError::new(
                "invalid_arguments",
                format!("limit must be 1–{MAX_OBSERVE_LIMIT} and waitMs at most {MAX_OBSERVE_WAIT_MS}"),
            ));
        }
        Ok(limit)
    }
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
    pub project: Option<std::path::PathBuf>,
}

#[cfg(test)]
#[path = "tests/agentic.rs"]
mod tests;
