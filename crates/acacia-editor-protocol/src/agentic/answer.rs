//! What every host of `list`, `run` and `observe` does alike with a request and
//! with its answer, whichever routes it serves.

use acacia_scripting_tools::{RouteDescriptor, RouteError, RouteKind};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Caller, RunArguments, not_for_agents, read_only_refusal, request};
use crate::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{RouteSpec, validate_argument_types},
};

/// What the caller of a `run` reaches, wherever the call is answered.
pub struct Access {
    caller: Caller,
    read_only: bool,
}

impl Access {
    pub fn of(args: &RunArguments) -> Self {
        Self {
            caller: args.caller,
            read_only: args.read_only,
        }
    }

    /// Why the caller may not run `route`, if it may not.
    pub fn refusal(&self, route: &RouteDescriptor) -> Option<RouteError> {
        if !self.caller.reaches(route) {
            return Some(not_for_agents(&route.name));
        }
        (self.read_only && route.kind != RouteKind::Query).then(|| read_only_refusal(&route.name))
    }
}

/// The arguments of `request`, as the type its verb or route takes.
pub fn decode_arguments<T: DeserializeOwned>(request: &EditorHostRequest) -> Result<T, RouteError> {
    serde_json::to_value(&request.arguments)
        .and_then(serde_json::from_value)
        .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))
}

/// Refuse `args` that are not of the types `spec` declares, and answer the
/// request that calls its route with those that are.
pub fn check_arguments(spec: &RouteSpec, args: &Value) -> Result<EditorHostRequest, RouteError> {
    let request =
        request(spec.api, args.clone()).map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
    validate_argument_types(spec, &request.arguments)
        .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
    Ok(request)
}

/// The response that carries `answer`. A refusal is its value too, for a client
/// that tells one from another by its code.
pub fn response(answer: Result<Value, RouteError>) -> EditorHostResponse {
    match answer {
        Ok(value) => {
            let failed = value["failed"] == true;
            let mut response = EditorHostResponse::success(Some(EditorHostValue::from_json(value)));
            if failed {
                response.error = Some(EditorHostError {
                    kind: EditorHostErrorKind::State,
                    message: "Operation failed; see result for details".into(),
                });
            }
            response
        }
        Err(error) => {
            let mut response = EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
            response.value = Some(EditorHostValue::from_json(json!({"error": error})));
            response
        }
    }
}

/// The refusal `response` carries, if it is one.
pub fn refusal_of(response: &EditorHostResponse) -> Option<RouteError> {
    response.error.as_ref()?;
    let mut value = serde_json::to_value(&response.value).ok()?;
    serde_json::from_value(value.get_mut("error")?.take()).ok()
}

#[cfg(test)]
#[path = "../tests/agentic/answer.rs"]
mod tests;
