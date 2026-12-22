use std::net::SocketAddr;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use acacia_app::{App, LaunchValues, Plugin};
use acacia_ecs::{Phase, Res, ResMut, Resource};
use http::header::{CONTENT_TYPE, HeaderName};
use http::{HeaderMap, HeaderValue, Method, StatusCode};

use crate::HttpServerError;
use crate::route::{ExecutionKind, RouteId, RouteParam};

mod bridge;
mod lifecycle;
mod response;
mod transport;

pub use self::lifecycle::{HttpServer, HttpStartAdmission, install_start_admission};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpHeaders {
    pub(crate) inner: HeaderMap,
}

impl HttpHeaders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.inner.contains_key(name)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.inner.get(name).and_then(|value| value.to_str().ok())
    }

    pub fn get_bytes(&self, name: &str) -> Option<&[u8]> {
        self.inner.get(name).map(HeaderValue::as_bytes)
    }

    pub fn get_all(&self, name: &str) -> Vec<&str> {
        self.inner
            .get_all(name)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect()
    }

    pub fn insert(&mut self, name: &str, value: &str) -> Result<(), HttpServerError> {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| HttpServerError::InvalidResponse(format!("invalid HTTP header name: {error}")))?;
        let value = HeaderValue::from_str(value)
            .map_err(|error| HttpServerError::InvalidResponse(format!("invalid HTTP header value: {error}")))?;
        self.inner.insert(name, value);
        Ok(())
    }

    pub fn append(&mut self, name: &str, value: &str) -> Result<(), HttpServerError> {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| HttpServerError::InvalidResponse(format!("invalid HTTP header name: {error}")))?;
        let value = HeaderValue::from_str(value)
            .map_err(|error| HttpServerError::InvalidResponse(format!("invalid HTTP header value: {error}")))?;
        self.inner.append(name, value);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> bool {
        self.inner.remove(name).is_some()
    }

    pub fn entries(&self) -> Vec<(&str, &str)> {
        self.inner
            .iter()
            .filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?)))
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct ServerHttpRequest {
    pub generation: u64,
    pub request_id: u64,
    pub route_id: RouteId,
    pub execution: ExecutionKind,
    pub method: Method,
    pub target: String,
    pub remote_address: SocketAddr,
    pub headers: HttpHeaders,
    pub params: Vec<RouteParam>,
    pub body: Vec<u8>,
    deadline: Instant,
}

impl ServerHttpRequest {
    pub fn path(&self) -> &str {
        self.target.split_once('?').map_or(&self.target, |(path, _)| path)
    }

    pub fn remaining_time(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: StatusCode,
    pub headers: HttpHeaders,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn new(status: StatusCode, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: HttpHeaders::new(),
            body: body.into(),
        }
    }

    pub fn json(status: StatusCode, body: impl Into<Vec<u8>>) -> Self {
        let mut response = Self::new(status, body);
        response.headers.inner.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        response
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Result<Self, HttpServerError> {
        self.headers.insert(name, value)?;
        Ok(self)
    }

    pub fn append_header(mut self, name: &str, value: &str) -> Result<Self, HttpServerError> {
        self.headers.append(name, value)?;
        Ok(self)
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

/// The launch key a running server's bound address is published under.
const BOUND_KEY: &str = "http.bound";

/// The generation whose bound address was published last. Generations start
/// at 1, so 0 is none.
#[derive(Default)]
struct PublishedGeneration(u64);

impl Resource for PublishedGeneration {}

/// Publishes a running server's address once per start.
fn publish_bound_address(
    server: Res<HttpServer>,
    mut published: ResMut<PublishedGeneration>,
    values: Option<ResMut<LaunchValues>>,
) {
    let Some(mut values) = values else {
        return;
    };
    let HttpServerStatus {
        state: HttpServerState::Running,
        generation,
        bound_addr: Some(address),
        ..
    } = server.status()
    else {
        return;
    };
    if generation == published.0 {
        return;
    }
    published.0 = generation;
    if let Err(error) = values.publish(BOUND_KEY, address.to_string()) {
        tracing::error!(%error, "failed to publish the HTTP server's bound address");
    }
}

/// Installs one stopped [`HttpServer`] in the World. Each time that server
/// starts, its bound address is published as the launch value `http.bound`.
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
        app.add_resource(PublishedGeneration::default());
        app.add_system(Phase::EarlyUpdate, publish_bound_address);
        let server = self.server.clone();
        app.add_shutdown_hook("http-server", move |_world| {
            if server.status().state != HttpServerState::Stopped {
                server.stop()?;
            }
            Ok(())
        });
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "tests/server/mod.rs"]
mod tests;
