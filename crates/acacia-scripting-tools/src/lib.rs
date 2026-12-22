//! The contract between a host and the script languages that serve routes.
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

    /// What follows the owner in the name of a route of this scope.
    const fn name_prefix(self) -> &'static str {
        match self {
            Self::Launcher => "Launcher",
            Self::Project => "Project",
            Self::Session => "Editor.Session",
            Self::Window => "Editor.Window",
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
pub struct RouteError {
    pub code: String,
    pub message: String,
}

impl RouteError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RouteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for RouteError {}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AgenticOutcome {
    Success { value: Value },
    Failure { error: RouteError },
}

impl From<Result<Value, RouteError>> for AgenticOutcome {
    fn from(result: Result<Value, RouteError>) -> Self {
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

pub fn validate_name(name: &str) -> Result<(), RouteError> {
    if !is_valid_name(name) {
        return Err(RouteError::new(
            "invalid_name",
            "Route names must contain 1–160 ASCII letters, digits, dots, underscores or hyphens",
        ));
    }
    Ok(())
}

/// The owner of the engine's own routes, which no script or plugin may take.
const ENGINE_OWNER: &str = "Acacia";

/// Whether `name` can name a route of `scope` that a script or a native plugin
/// declares: its owner, the scope, then a service and an operation or the
/// operation alone, as in `MyStudio.Editor.Session.ExportLevels`.
pub fn validate_script_route_name(name: &str, scope: RouteScope) -> Result<(), RouteError> {
    validate_name(name)?;
    let refused = |problem: String| {
        Err(RouteError::new(
            "invalid_name",
            format!("Route name '{name}' {problem}"),
        ))
    };
    let prefix = scope.name_prefix();
    let Some((owner, rest)) = name
        .split_once('.')
        .and_then(|(owner, rest)| Some((owner, rest.strip_prefix(prefix)?.strip_prefix('.')?)))
    else {
        return refused(format!(
            "does not name the {} scope: expected `<Owner>.{prefix}.<Service>.<Operation>` or \
             `<Owner>.{prefix}.<Operation>`",
            scope.as_str()
        ));
    };
    if owner == ENGINE_OWNER {
        return refused(format!(
            "has the engine's owner `{ENGINE_OWNER}`: use your studio's or plugin's name"
        ));
    }
    let segments: Vec<&str> = rest.split('.').collect();
    if segments.len() > 2 {
        return refused(format!(
            "has {} segments after `{owner}.{prefix}`, not one or two",
            segments.len()
        ));
    }
    if let Some(segment) = std::iter::once(&owner)
        .chain(&segments)
        .find(|segment| !is_pascal_case(segment))
    {
        return refused(format!("has the segment `{segment}`, which is not PascalCase"));
    }
    if prefix.rsplit('.').next() == segments.first().copied() {
        return refused(format!("repeats its scope in `{}`", segments[0]));
    }
    Ok(())
}

fn is_pascal_case(segment: &str) -> bool {
    segment.starts_with(|first: char| first.is_ascii_uppercase())
        && segment.bytes().all(|byte| byte.is_ascii_alphanumeric())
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
    pub fn from_parts(operation: &str, arguments: &Value) -> Result<Self, RouteError> {
        let mut message = json!({ "operation": operation });
        if !arguments.is_null() {
            message["arguments"] = arguments.clone();
        }
        serde_json::from_value(message).map_err(|error| RouteError::new("invalid_request", error.to_string()))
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
    fn call(&self, request: &RouteRequest) -> Result<Value, RouteError>;

    fn list(&self) -> Result<Vec<RouteDescriptor>, RouteError> {
        serde_json::from_value(self.call(&RouteRequest::List)?)
            .map_err(|error| RouteError::new("invalid_descriptor", error.to_string()))
    }

    fn invoke(&self, request: &RouteRequest) -> Result<AgenticInvocation, RouteError> {
        serde_json::from_value(self.call(request)?)
            .map_err(|error| RouteError::new("invalid_result", error.to_string()))
    }
}
