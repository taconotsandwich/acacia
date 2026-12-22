use crate::{EditorSessionError, plugins::PluginScope};
pub use acacia_script_rs::script::editor::{RouteSchema, route};
use acacia_scripting_tools::{AgenticCall, AgenticInvocation, AgenticOutcome, RouteDescriptor, RouteRequest};
pub use acacia_scripting_tools::{RouteError, RouteKind, RouteScope};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

#[doc(hidden)]
pub struct RouteRegistration {
    pub plugin: &'static str,
    pub name: &'static str,
    pub describe: fn() -> RouteDescriptor,
    pub invoke: fn(Value) -> InvocationFuture,
}

#[doc(hidden)]
pub type InvocationFuture = Pin<Box<dyn Future<Output = Result<Value, RouteError>>>>;

#[acacia_script_host::export::linkme::distributed_slice]
#[linkme(crate = acacia_script_host::export::linkme)]
#[doc(hidden)]
pub static ROUTES: [RouteRegistration] = [..];

fn list(plugins: &PluginScope) -> Result<Value, EditorSessionError> {
    let mut descriptors = Vec::new();
    for route in ROUTES.iter().filter(|route| plugins.admits(route.plugin)) {
        let descriptor = crate::session::catch_panic(|| Ok((route.describe)()), EditorSessionError::CallbackPanicked)?;
        acacia_scripting_tools::validate_script_route_name(&descriptor.name, descriptor.scope)?;
        descriptors.push(descriptor);
    }
    descriptors.sort_by(|a, b| a.name.cmp(&b.name));
    if descriptors.windows(2).any(|pair| pair[0].name == pair[1].name) {
        return Err(EditorSessionError::DuplicateRouteName);
    }
    serde_json::to_value(descriptors).map_err(EditorSessionError::EncodeResponse)
}

fn invoke(plugins: &PluginScope, call: AgenticCall) -> Result<InvocationFuture, EditorSessionError> {
    let mut matches = ROUTES
        .iter()
        .filter(|route| plugins.admits(route.plugin) && route.name == call.operation);
    match (matches.next(), matches.next()) {
        (Some(route), None) => {
            crate::session::catch_panic(|| Ok((route.invoke)(call.args)), EditorSessionError::CallbackPanicked)
        }
        (None, _) => Err(EditorSessionError::RouteNotFound { name: call.operation }),
        _ => Err(EditorSessionError::MultipleRoutes { name: call.operation }),
    }
}

#[derive(Default)]
pub(crate) struct Invocations(RefCell<BTreeMap<String, InvocationFuture>>);

impl Invocations {
    pub fn call(&self, plugins: &PluginScope, operation: &str, arguments: &Value) -> Result<Value, EditorSessionError> {
        let request = RouteRequest::from_parts(operation, arguments)?;
        let invocation = match request {
            RouteRequest::List => return list(plugins),
            RouteRequest::Start { id, call } => {
                if self.0.borrow().contains_key(&id) {
                    return Err(EditorSessionError::InvocationAlreadyExists { id });
                }
                let future = invoke(plugins, call)?;
                self.0.borrow_mut().insert(id.clone(), future);
                self.poll(&id)?
            }
            RouteRequest::Poll { id } => self.poll(&id)?,
            RouteRequest::Cancel { id } => self.stop(&id, RouteError::new("cancelled", "Invocation cancelled"))?,
            RouteRequest::Abandon { id } => self.stop(
                &id,
                RouteError::new("abandoned", "The invocation ignored cancellation and was abandoned"),
            )?,
        };
        serde_json::to_value(invocation).map_err(EditorSessionError::EncodeResponse)
    }

    // No registry borrow survives a poll or destructor that can call the host.
    fn take(&self, id: &str) -> Result<InvocationFuture, EditorSessionError> {
        self.0
            .borrow_mut()
            .remove(id)
            .ok_or_else(|| EditorSessionError::InvocationNotPending { id: id.to_owned() })
    }

    // The host polls every pending invocation each tick, so a wake-up would add
    // nothing, and a waker of its own keeps Rust types out of the contract.
    fn poll(&self, id: &str) -> Result<AgenticInvocation, EditorSessionError> {
        let mut invocation = self.take(id)?;
        let polled =
            crate::session::catch_callback(|| invocation.as_mut().poll(&mut Context::from_waker(Waker::noop())))
                .unwrap_or_else(|panic| Poll::Ready(Err(RouteError::new("tool_panicked", panic.0))));
        Ok(match polled {
            Poll::Pending => {
                self.0.borrow_mut().insert(id.into(), invocation);
                AgenticInvocation::Pending
            }
            Poll::Ready(result) => {
                let dropped = crate::session::catch_callback(|| drop(invocation));
                AgenticInvocation::Complete {
                    outcome: AgenticOutcome::from(
                        dropped
                            .map_err(|panic| RouteError::new("tool_panicked", panic.0))
                            .and(result),
                    ),
                }
            }
        })
    }

    // Dropping a future stops it, so a Rust route cannot ignore cancellation.
    fn stop(&self, id: &str, reason: RouteError) -> Result<AgenticInvocation, EditorSessionError> {
        let invocation = self.take(id)?;
        let result = crate::session::catch_callback(|| drop(invocation));
        Ok(AgenticInvocation::Complete {
            outcome: AgenticOutcome::from(Err(match result {
                Ok(()) => reason,
                Err(panic) => RouteError::new("tool_panicked", panic.0),
            })),
        })
    }

    pub fn clear(&self) -> Vec<String> {
        let pending = std::mem::take(&mut *self.0.borrow_mut());
        pending
            .into_values()
            .filter_map(|invocation| {
                crate::session::catch_callback(|| drop(invocation))
                    .err()
                    .map(|panic| panic.0)
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/route_invocations.rs"]
mod tests;
