use crate::{
    editor_services::EditorServices, managed_editor::ExtensionProvider,
    render_coordinator::tick::EditorSurfaceMetrics,
};
use acacia_editor_protocol::{
    agentic::*, routes, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_scripting_tools::{
    AgenticError, AgenticProvider, AgenticRequest, AgenticToolDescriptor,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

mod events;
pub(crate) mod jobs;
mod output;
pub(crate) use events::Events;

fn decode<T: DeserializeOwned>(request: &EditorHostRequest) -> Result<T, AgenticError> {
    serde_json::to_value(&request.arguments)
        .and_then(serde_json::from_value)
        .map_err(|error| AgenticError::new("invalid_arguments", error.to_string()))
}

pub(crate) fn dispatch(
    services: &EditorServices,
    _metrics: EditorSurfaceMetrics,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let result = match request.api.as_str() {
        "agentic.list" => decode(request).and_then(|args| list(services, args)),
        "agentic.run" => decode(request).and_then(|args| jobs::submit(services, args)),
        "agentic.observe" => decode::<ObserveArguments>(request).and_then(|args| {
            let job = args
                .job_id
                .as_deref()
                .map(|id| services.agentic_jobs.borrow().observe(id))
                .transpose()?;
            let mut value = services.agentic_events.borrow().observe(args)?;
            if let Some(job) = job {
                value["job"] = job;
            }
            Ok(value)
        }),
        "agentic.session" => Ok(
            json!({"mode":if services.headless {"headless"} else {"live"},"project":services.project_root(),"session":services.agentic_events.borrow().id(),"pid":std::process::id()}),
        ),
        "agentic.stop" if services.headless => {
            services.agentic_jobs.borrow_mut().cancel_all();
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

/// C# tools, reached through the managed startup session.
struct ManagedTools;

impl AgenticProvider for ManagedTools {
    fn call(&self, request: &AgenticRequest) -> Result<Value, AgenticError> {
        crate::managed_editor::invoke_startup_json(
            "InvokeStartupAgentic",
            &json!(request).to_string(),
        )
        .map_err(|error| AgenticError::new("provider_failed", error.to_string()))
    }
}

/// Rust tools, in a project's image or a linked package editor.
struct RustTools<'a> {
    services: &'a EditorServices,
    owner: ExtensionProvider,
}

impl AgenticProvider for RustTools<'_> {
    fn call(&self, request: &AgenticRequest) -> Result<Value, AgenticError> {
        self.services
            .call_rust_editor(self.owner, request.operation(), request.arguments())
            .map_err(|error| AgenticError::new("provider_failed", error))
    }
}

/// The one place the runner learns which language owns a tool.
fn provider(services: &EditorServices, owner: ExtensionProvider) -> Box<dyn AgenticProvider + '_> {
    match owner {
        ExtensionProvider::CoreClr => Box::new(ManagedTools),
        owner => Box::new(RustTools { services, owner }),
    }
}

fn descriptors(
    services: &EditorServices,
) -> Result<Vec<(AgenticToolDescriptor, Option<ExtensionProvider>)>, AgenticError> {
    let mut tools: Vec<_> = routes::route_specs()
        .filter(|spec| !services.headless || spec.binding.host().is_some())
        .map(|spec| (route_descriptor(spec), None))
        .collect();
    tools.push((jobs::cancel_descriptor(), None));
    let mut owners = services.rust_providers();
    if services.uses_managed_extensions() {
        owners.push(ExtensionProvider::CoreClr);
    }
    for owner in owners {
        let declared = provider(services, owner).list()?;
        tools.extend(declared.into_iter().map(|tool| (tool, Some(owner))));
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
