use crate::plugins::PluginScope;
pub use acacia_script_rs::editor::{AgenticSchema, agentic_tool};
use acacia_scripting_tools::{AgenticCall, AgenticInvocation, AgenticOutcome, AgenticRequest};
pub use acacia_scripting_tools::{AgenticError, AgenticToolDescriptor, AgenticToolKind};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

#[doc(hidden)]
pub use {schemars, serde, serde_json};

#[doc(hidden)]
pub struct Registration {
    pub plugin: &'static str,
    pub name: &'static str,
    pub describe: fn() -> AgenticToolDescriptor,
    pub invoke: fn(Value) -> InvocationFuture,
}

#[doc(hidden)]
pub type InvocationFuture = Pin<Box<dyn Future<Output = Result<Value, AgenticError>>>>;

#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
#[doc(hidden)]
pub static TOOLS: [Registration] = [..];

fn list(plugins: &PluginScope) -> Result<Value, String> {
    let mut descriptors = Vec::new();
    for tool in TOOLS.iter().filter(|tool| plugins.admits(tool.plugin)) {
        acacia_scripting_tools::validate_name(tool.name).map_err(|error| error.to_string())?;
        descriptors.push(crate::session::catch_callback(|| Ok((tool.describe)()))?);
    }
    descriptors.sort_by(|a, b| a.name.cmp(&b.name));
    if descriptors
        .windows(2)
        .any(|pair| pair[0].name == pair[1].name)
    {
        return Err("Multiple agentic tools declare the same name".into());
    }
    serde_json::to_value(descriptors).map_err(|error| error.to_string())
}

fn invoke(plugins: &PluginScope, call: AgenticCall) -> Result<InvocationFuture, String> {
    let mut matches = TOOLS
        .iter()
        .filter(|tool| plugins.admits(tool.plugin) && tool.name == call.operation);
    match (matches.next(), matches.next()) {
        (Some(tool), None) => crate::session::catch_callback(|| Ok((tool.invoke)(call.args))),
        (None, _) => Err(format!("No tool named '{}' is loaded", call.operation)),
        _ => Err("Multiple tools declare this name".into()),
    }
}

#[derive(Default)]
pub(crate) struct Invocations(RefCell<BTreeMap<String, InvocationFuture>>);

impl Invocations {
    pub fn call(
        &self,
        plugins: &PluginScope,
        operation: &str,
        arguments: &Value,
    ) -> Result<Value, String> {
        let request =
            AgenticRequest::from_parts(operation, arguments).map_err(|error| error.to_string())?;
        let invocation = match request {
            AgenticRequest::List => return list(plugins),
            AgenticRequest::Start { id, call } => {
                if self.0.borrow().contains_key(&id) {
                    return Err("Invocation already exists".into());
                }
                let future = invoke(plugins, call)?;
                self.0.borrow_mut().insert(id.clone(), future);
                self.poll(&id)?
            }
            AgenticRequest::Poll { id } => self.poll(&id)?,
            AgenticRequest::Cancel { id } => {
                self.stop(&id, AgenticError::new("cancelled", "Invocation cancelled"))?
            }
            AgenticRequest::Abandon { id } => self.stop(
                &id,
                AgenticError::new(
                    "abandoned",
                    "The invocation ignored cancellation and was abandoned",
                ),
            )?,
        };
        serde_json::to_value(invocation).map_err(|error| error.to_string())
    }

    // No registry borrow survives a poll or destructor that can call the host.
    fn take(&self, id: &str) -> Result<InvocationFuture, String> {
        self.0
            .borrow_mut()
            .remove(id)
            .ok_or_else(|| "Invocation is no longer pending".to_owned())
    }

    // The host polls every pending invocation each tick, so a wake-up would add
    // nothing, and a waker of its own keeps Rust types out of the contract.
    fn poll(&self, id: &str) -> Result<AgenticInvocation, String> {
        let mut invocation = self.take(id)?;
        let polled = crate::session::catch_callback(|| {
            Ok(invocation
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())))
        })
        .unwrap_or_else(|error| Poll::Ready(Err(AgenticError::new("tool_panicked", error))));
        Ok(match polled {
            Poll::Pending => {
                self.0.borrow_mut().insert(id.into(), invocation);
                AgenticInvocation::Pending
            }
            Poll::Ready(result) => {
                let dropped = crate::session::catch_callback(|| {
                    drop(invocation);
                    Ok(())
                });
                AgenticInvocation::Complete {
                    outcome: AgenticOutcome::from(
                        dropped
                            .map_err(|error| AgenticError::new("tool_panicked", error))
                            .and(result),
                    ),
                }
            }
        })
    }

    // Dropping a future stops it, so a Rust tool cannot ignore cancellation.
    fn stop(&self, id: &str, reason: AgenticError) -> Result<AgenticInvocation, String> {
        let invocation = self.take(id)?;
        let result = crate::session::catch_callback(|| {
            drop(invocation);
            Ok(())
        });
        Ok(AgenticInvocation::Complete {
            outcome: AgenticOutcome::from(Err(match result {
                Ok(()) => reason,
                Err(error) => AgenticError::new("tool_panicked", error),
            })),
        })
    }

    pub fn clear(&self) -> Vec<String> {
        let pending = std::mem::take(&mut *self.0.borrow_mut());
        pending
            .into_values()
            .filter_map(|invocation| {
                crate::session::catch_callback(|| {
                    drop(invocation);
                    Ok(())
                })
                .err()
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/agentic_invocations.rs"]
mod tests;
