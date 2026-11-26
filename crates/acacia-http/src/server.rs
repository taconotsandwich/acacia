use std::net::SocketAddr;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use acacia_app::{App, Plugin};
#[cfg(feature = "ffi")]
use acacia_ecs::{Phase, World};
use bytes::Bytes;
use http::header::CONTENT_TYPE;
use http::{HeaderMap, HeaderValue, Method, StatusCode};

use crate::route::{ExecutionKind, RouteId, RouteParam};

mod bridge;
mod lifecycle;
mod response;
mod transport;

pub use self::lifecycle::{HttpServer, HttpStartAdmission, install_start_admission};

/// The per-frame managed HTTP pump. It cannot unwind: a panic in a Rust pump
/// aborts the process, and a C# `UnmanagedCallersOnly` pump already ends the
/// process on an unhandled exception.
#[cfg(feature = "ffi")]
pub type HttpPumpCallback = extern "C" fn() -> u32;

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub generation: u64,
    pub request_id: u64,
    pub route_id: RouteId,
    pub execution: ExecutionKind,
    pub method: Method,
    pub target: String,
    pub remote_addr: SocketAddr,
    pub headers: HeaderMap,
    pub params: Vec<RouteParam>,
    pub body: Bytes,
    deadline: Instant,
}

impl HttpRequest {
    pub fn path(&self) -> &str {
        self.target
            .split_once('?')
            .map_or(&self.target, |(path, _)| path)
    }

    pub fn remaining_time(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl HttpResponse {
    pub fn new(status: StatusCode, body: impl Into<Bytes>) -> Self {
        Self {
            status,
            headers: HeaderMap::new(),
            body: body.into(),
        }
    }

    pub fn json(status: StatusCode, body: impl Into<Bytes>) -> Self {
        let mut response = Self::new(status, body);
        response.headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        response
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpServerState {
    Stopped,
    Running,
    Stopping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpStartInfo {
    pub generation: u64,
    pub bound_addr: SocketAddr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpServerStatus {
    pub state: HttpServerState,
    pub generation: u64,
    pub bound_addr: Option<SocketAddr>,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HttpStats {
    pub generation: u64,
    pub accepted_connections: u64,
    pub active_connections: u64,
    pub rejected_connections: u64,
    pub received_requests: u64,
    pub accepted_requests: u64,
    pub completed_requests: u64,
    pub rejected_requests: u64,
    pub timed_out_requests: u64,
    pub aborted_requests: u64,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub active_requests: u64,
    pub pending_requests: u64,
    pub pending_bytes: u64,
    pub queued_requests: u64,
    pub peak_pending_requests: u64,
    pub peak_pending_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestProbe {
    pub generation: u64,
    pub request_id: u64,
    pub required_bytes: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RequestAborted {
    pub generation: u64,
    pub request_id: u64,
}

pub struct HttpPlugin {
    server: HttpServer,
}

impl HttpPlugin {
    pub fn new() -> Self {
        Self {
            server: HttpServer::new(),
        }
    }

    pub fn server(&self) -> HttpServer {
        self.server.clone()
    }
}

impl Default for HttpPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for HttpPlugin {
    fn build(&self, app: &mut App) {
        assert!(
            app.world.get_resource::<HttpServer>().is_none(),
            "HttpPlugin can install only one HttpServer per World"
        );
        app.add_resource(self.server.clone());
        #[cfg(feature = "ffi")]
        crate::ffi::register();
        #[cfg(feature = "ffi")]
        app.add_exclusive_system_to_set(Phase::EarlyUpdate, "http_managed_pump", pump_managed_http);
        let server = self.server.clone();
        app.add_shutdown_hook("http-server", move |_world| {
            if server.status().state != HttpServerState::Stopped {
                server.stop().map_err(|error| error.to_string())?;
            }
            Ok(())
        });
    }
}

#[cfg(feature = "ffi")]
fn pump_managed_http(world: &mut World) {
    let callback = world
        .get_resource::<HttpServer>()
        .and_then(|server| server.pump_callback());
    let Some(callback) = callback else {
        return;
    };
    let Some(scope) = world
        .get_resource::<acacia_scripting_core::ScriptDispatchScope>()
        .map(|scope| *scope)
    else {
        tracing::error!("HTTP managed pump requires ScriptDispatchScope");
        return;
    };
    let mut callback_status = None;
    let scope_result = {
        let mut pump = |world: &mut World| {
            let status = acacia_scripting_core::ffi::world_ptr::cross_world(world, || callback());
            callback_status = Some(status);
            if status != 0 {
                acacia_scripting_core::script_fatal::report(
                    acacia_scripting_core::script_fatal::EngineAccessFatal {
                        violation:
                            acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
                        entity_bits: 0,
                        script_type_id: 0,
                        message: format!("HTTP managed pump returned fatal status {status}"),
                    },
                );
            }
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.run(world, &mut pump)))
    };
    let accepted = match scope_result {
        Ok(accepted) => accepted,
        Err(_) => {
            if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
                acacia_scripting_core::managed_dispatch::bail_if_managed_dispatch_failed(world);
            }
            tracing::error!("HTTP managed pump panicked");
            return;
        }
    };
    match callback_status {
        Some(0) => {}
        Some(status) => tracing::error!(status, "HTTP managed pump returned an error"),
        None if accepted => {
            tracing::error!("HTTP managed pump ScriptDispatchScope omitted the callback");
        }
        None => tracing::error!("HTTP managed pump ScriptDispatchScope rejected the callback"),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "tests/server/mod.rs"]
mod tests;
