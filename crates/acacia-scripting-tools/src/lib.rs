//! The contract between a host and the script languages that expose tools to
//! agents.
//!
//! Only these serialized values cross between them, so a language joins by
//! decoding [`RouteRequest`] and answering in these shapes. A language keeps
//! its own tasks or futures on its side: nothing specific to one language, Rust
//! included, crosses the contract.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteKind {
    Query,
    #[default]
    Mutation,
}

/// What a route acts on.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteScope {
    /// The launcher's own state and the editors it starts.
    Launcher,
    /// A project folder, open in an editor or not.
    Project,
    /// The state of one open project, in a headed or a headless editor.
    Session,
    /// The windows of a headed editor.
    Window,
}

impl RouteScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Project => "project",
            Self::Session => "session",
            Self::Window => "window",
        }
    }
}

/// A route a language serves: its name, what it acts on, whether it reads or
/// changes state, whether agents may call it, and its argument and result schemas.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteDescriptor {
    pub name: String,
    pub description: String,
    pub scope: RouteScope,
    pub kind: RouteKind,
    pub agent: bool,
    pub input_schema: Value,
    pub output_schema: Value,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgenticError {
    pub code: String,
    pub message: String,
}

impl AgenticError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AgenticError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AgenticError {}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AgenticOutcome {
    Success { value: Value },
    Failure { error: AgenticError },
}

impl From<Result<Value, AgenticError>> for AgenticOutcome {
    fn from(result: Result<Value, AgenticError>) -> Self {
        match result {
            Ok(value) => Self::Success { value },
            Err(error) => Self::Failure { error },
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgenticCall {
    pub operation: String,
    #[serde(default = "empty_arguments")]
    pub args: Value,
}

pub fn empty_arguments() -> Value {
    json!({})
}

/// Whether a route `name` contains 1–160 ASCII letters, digits, dots, underscores or hyphens.
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 160 && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub fn validate_name(name: &str) -> Result<(), AgenticError> {
    if !is_valid_name(name) {
        return Err(AgenticError::new(
            "invalid_name",
            "Route names must contain 1–160 ASCII letters, digits, dots, underscores or hyphens",
        ));
    }
    Ok(())
}

/// What a host asks of a language. A started invocation belongs to the language
/// until it answers with a terminal [`AgenticInvocation`].
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "operation", content = "arguments")]
pub enum RouteRequest {
    #[serde(rename = "routeList")]
    List,
    #[serde(rename = "routeStart")]
    Start { id: String, call: AgenticCall },
    #[serde(rename = "routePoll")]
    Poll { id: String },
    #[serde(rename = "routeCancel")]
    Cancel { id: String },
    /// Stop waiting for an invocation that ignored [`Self::Cancel`]. The language
    /// forgets it, answers `abandoned`, and runs none of its code again.
    #[serde(rename = "routeAbandon")]
    Abandon { id: String },
}

impl RouteRequest {
    /// The request an `operation` and its `arguments` spell, for a transport
    /// that carries them apart.
    pub fn from_parts(operation: &str, arguments: &Value) -> Result<Self, AgenticError> {
        let mut message = json!({ "operation": operation });
        if !arguments.is_null() {
            message["arguments"] = arguments.clone();
        }
        serde_json::from_value(message).map_err(|error| AgenticError::new("invalid_request", error.to_string()))
    }

    pub fn operation(&self) -> &'static str {
        match self {
            Self::List => "routeList",
            Self::Start { .. } => "routeStart",
            Self::Poll { .. } => "routePoll",
            Self::Cancel { .. } => "routeCancel",
            Self::Abandon { .. } => "routeAbandon",
        }
    }

    pub fn arguments(&self) -> Value {
        match self {
            Self::List => Value::Null,
            Self::Start { id, call } => json!({ "id": id, "call": call }),
            Self::Poll { id } | Self::Cancel { id } | Self::Abandon { id } => json!({ "id": id }),
        }
    }
}

/// A language's answer to a start, poll or cancel request.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum AgenticInvocation {
    Pending,
    Complete { outcome: AgenticOutcome },
}

/// One language as a host sees it.
pub trait AgenticProvider {
    fn call(&self, request: &RouteRequest) -> Result<Value, AgenticError>;

    fn list(&self) -> Result<Vec<RouteDescriptor>, AgenticError> {
        serde_json::from_value(self.call(&RouteRequest::List)?)
            .map_err(|error| AgenticError::new("invalid_descriptor", error.to_string()))
    }

    fn invoke(&self, request: &RouteRequest) -> Result<AgenticInvocation, AgenticError> {
        serde_json::from_value(self.call(request)?)
            .map_err(|error| AgenticError::new("invalid_result", error.to_string()))
    }
}
