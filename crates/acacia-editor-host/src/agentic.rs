use crate::{
    editor_services::EditorServices, managed_editor::ExtensionProvider,
    render_coordinator::tick::EditorSurfaceMetrics,
};
use acacia_editor_protocol::{
    agentic::*, routes, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_scripting_tools::{AgenticError, AgenticOutcome, AgenticToolDescriptor};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

mod events;
mod output;
pub(crate) use events::Events;

fn decode<T: DeserializeOwned>(request: &EditorHostRequest) -> Result<T, AgenticError> {
    serde_json::to_value(&request.arguments)
        .and_then(serde_json::from_value)
        .map_err(|error| AgenticError::new("invalid_arguments", error.to_string()))
}

pub(crate) fn dispatch(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let result = match request.api.as_str() {
        "agentic.list" => decode(request).and_then(|args| list(services, args)),
        "agentic.run" => decode(request).and_then(|args| run(services, metrics, args)),
        "agentic.observe" => {
            decode(request).and_then(|args| services.agentic_events.borrow().observe(args))
        }
        "agentic.session" => Ok(
            json!({"mode":if services.headless {"headless"} else {"live"},"project":services.project_root(),"session":services.agentic_events.borrow().id(),"pid":std::process::id()}),
        ),
        "agentic.stop" if services.headless => {
            services.agentic_stop.set(true);
            Ok(json!({"stopping":true}))
        }
        _ => return None,
    };
    Some(match result {
        Ok(value) => {
            let failed = value["failed"] == true;
            let mut response = EditorHostResponse::success(Some(EditorHostValue::from_json(value)));
            if failed {
                response.error = Some(acacia_editor_protocol::EditorHostError {
                    kind: EditorHostErrorKind::State,
                    message: "Operation failed; see result for details".into(),
                });
            }
            response
        }
        Err(error) => {
            let mut response =
                EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
            response.value = Some(EditorHostValue::from_json(json!({"error":error})));
            response
        }
    })
}

fn provider_call(
    services: &EditorServices,
    provider: ExtensionProvider,
    operation: &str,
    arguments: Value,
) -> Result<Value, AgenticError> {
    let result = match provider {
        ExtensionProvider::CoreClr => crate::managed_editor::invoke_startup_json(
            "InvokeStartupAgentic",
            &json!({"operation":operation,"arguments":arguments}).to_string(),
        )
        .map_err(|error| error.to_string()),
        provider => services.call_rust_editor(provider, operation, arguments),
    };
    result.map_err(|error| AgenticError::new("provider_failed", error))
}

fn descriptors(
    services: &EditorServices,
) -> Result<Vec<(AgenticToolDescriptor, Option<ExtensionProvider>)>, AgenticError> {
    let mut tools: Vec<_> = routes::route_specs()
        .filter(|spec| !services.headless || spec.binding.host().is_some())
        .map(|spec| (route_descriptor(spec), None))
        .collect();
    let mut providers = services.rust_providers();
    if services.uses_managed_extensions() {
        providers.push(ExtensionProvider::CoreClr);
    }
    for provider in providers {
        let declared: Vec<AgenticToolDescriptor> = serde_json::from_value(provider_call(
            services,
            provider,
            "agenticList",
            Value::Null,
        )?)
        .map_err(|error| AgenticError::new("invalid_descriptor", error.to_string()))?;
        tools.extend(declared.into_iter().map(|tool| (tool, Some(provider))));
    }
    tools.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
    if tools
        .windows(2)
        .any(|pair| pair[0].0.name == pair[1].0.name)
    {
        return Err(AgenticError::new(
            "duplicate_tool",
            "A loaded extension conflicts with another tool name",
        ));
    }
    Ok(tools)
}

fn list(services: &EditorServices, args: ListArguments) -> Result<Value, AgenticError> {
    let limit = args.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(AgenticError::new(
            "invalid_arguments",
            "limit must be 1–500",
        ));
    }
    let tools = descriptors(services)?;
    let tools: Vec<_> = tools
        .into_iter()
        .filter(|(tool, _)| {
            args.operation
                .as_ref()
                .is_none_or(|name| name == &tool.name)
                && args.query.as_ref().is_none_or(|query| {
                    let query = query.to_lowercase();
                    tool.name.to_lowercase().contains(&query)
                        || tool.description.to_lowercase().contains(&query)
                })
        })
        .map(|(tool, _)| {
            if args.schema {
                json!(tool)
            } else {
                json!({"name":tool.name,"description":tool.description,"kind":tool.kind})
            }
        })
        .collect();
    if args.operation.is_some() && tools.is_empty() {
        return Err(AgenticError::new(
            "missing_tool",
            "No matching operation is loaded",
        ));
    }
    let total = tools.len();
    let page: Vec<_> = tools.into_iter().skip(args.offset).take(limit).collect();
    let next = args.offset.saturating_add(page.len());
    Ok(json!({"tools":page,"total":total,"nextOffset":(next < total).then_some(next)}))
}

fn run(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    args: RunArguments,
) -> Result<Value, AgenticError> {
    let max_bytes = args.max_bytes.unwrap_or(64 * 1024);
    if !(1024..=MAX_MESSAGE_BYTES / 2).contains(&max_bytes) {
        return Err(AgenticError::new(
            "invalid_arguments",
            "maxBytes must be 1024–8388608",
        ));
    }
    let batch = args.batch.is_some();
    let calls = args.calls()?;
    let tools = descriptors(services)?;
    let mut results = Vec::new();
    let mut failed = false;
    for call in calls {
        let result = (|| {
            let (_, provider) = tools
                .iter()
                .find(|(tool, _)| tool.name == call.operation)
                .ok_or_else(|| {
                    AgenticError::new(
                        "missing_tool",
                        format!("No operation '{}' is loaded", call.operation),
                    )
                })?;
            if let Some(provider) = provider {
                let outcome: AgenticOutcome = serde_json::from_value(provider_call(
                    services,
                    *provider,
                    "agenticRun",
                    json!(call),
                )?)
                .map_err(|error| AgenticError::new("invalid_result", error.to_string()))?;
                return match outcome {
                    AgenticOutcome::Success { value } => Ok(value),
                    AgenticOutcome::Failure { error } => Err(error),
                };
            }
            let request =
                acacia_editor_protocol::agentic::request(&call.operation, call.args.clone())
                    .map_err(|error| AgenticError::new("invalid_arguments", error))?;
            let response = services.dispatch(&acacia_editor::host::EditorHost, metrics, &request);
            match response.error {
                Some(error) => Err(AgenticError::new(
                    format!("{:?}", error.kind),
                    error.message,
                )),
                None => serde_json::to_value(response.value)
                    .map_err(|error| AgenticError::new("invalid_result", error.to_string())),
            }
        })();
        failed = result.is_err();
        services.agentic_events.borrow_mut().push(
            "operation.completed",
            json!({"operation":call.operation,"success":!failed}),
        );
        results.push(json!(AgenticOutcome::from(result)));
        if failed {
            break;
        }
    }
    let mut output = if batch {
        json!({"results":results,"stoppedOnError":failed})
    } else {
        results.remove(0)
    };
    if failed {
        // Keep batch results in the response while propagating execution failure to adapters.
        output["failed"] = json!(true);
    }
    Ok(output::bounded(output, max_bytes))
}

#[cfg(test)]
mod tests;

pub(crate) fn validate_target(
    services: &EditorServices,
    target: &SessionTarget,
) -> Result<(), String> {
    let mode = if services.headless {
        "headless"
    } else {
        "live"
    };
    if target.session != services.agentic_events.borrow().id() || target.mode != mode {
        return Err("The selected editor session changed; reconnect explicitly".into());
    }
    if let Some(expected) = &target.project {
        let actual = services
            .project_root()
            .ok_or("The selected session has no open project")?;
        if expected.canonicalize().map_err(|error| error.to_string())?
            != actual.canonicalize().map_err(|error| error.to_string())?
        {
            return Err("The selected editor session has a different project open".into());
        }
    }
    Ok(())
}
