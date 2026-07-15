use std::convert::Infallible;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::sync::atomic::Ordering;
use std::sync::{mpsc as std_mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use acacia_app::{App, Plugin};
#[cfg(feature = "ffi")]
use acacia_ecs::{Phase, World};
use bytes::{Bytes, BytesMut};
use http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder as ConnectionBuilder;
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::route::{
    CanonicalPath, ExecutionKind, OperationalRoute, Resolution, RouteId, RouteParam,
};
use crate::{HttpError, HttpLimits};

mod bridge;
mod lifecycle;

pub use self::lifecycle::HttpServer;

use self::bridge::{HttpRequestDraft, IngressReservation, RunShared, StatsAtomic};

type ResponseBody = Full<Bytes>;
type HttpResult = Response<ResponseBody>;

#[cfg(feature = "ffi")]
pub type HttpPumpCallback = unsafe extern "C-unwind" fn() -> u32;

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

struct ActiveConnectionGuard {
    stats: Arc<StatsAtomic>,
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.stats
            .active_connections
            .fetch_sub(1, Ordering::Relaxed);
    }
}

struct ActiveRequestGuard {
    shared: Arc<RunShared>,
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.shared.end_request();
    }
}

struct PendingRequestGuard {
    shared: Arc<RunShared>,
    request_id: u64,
    cost: usize,
    _ingress: IngressReservation,
}

impl Drop for PendingRequestGuard {
    fn drop(&mut self) {
        self.shared.cancel(self.request_id);
        self.shared.finish_pending(self.cost);
    }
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
        .and_then(HttpServer::pump_callback);
    let Some(callback) = callback else {
        return;
    };
    let Some(scope) = world
        .get_resource::<acacia_scripting_core::ScriptDispatchScope>()
        .copied()
    else {
        tracing::error!("HTTP managed pump requires ScriptDispatchScope");
        return;
    };
    let mut callback_status = None;
    let mut pump = |_world: &mut World| {
        let status = unsafe { callback() };
        callback_status = Some(status);
        if status != 0 {
            acacia_scripting_core::script_fatal::report(
                acacia_scripting_core::script_fatal::EngineAccessFatal {
                    violation: acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
                    entity_bits: 0,
                    script_type_id: 0,
                    message: format!("HTTP managed pump returned fatal status {status}"),
                },
            );
        }
    };
    let scope_result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.run(world, &mut pump)));
    drop(pump);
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

fn server_thread_main(
    std_listener: StdTcpListener,
    shared: Arc<RunShared>,
    shutdown: oneshot::Receiver<()>,
    shutdown_grace: Duration,
    startup: std_mpsc::SyncSender<Result<(), String>>,
) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_io()
        .enable_time()
        .thread_name("acacia-http-worker")
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = startup.send(Err(error.to_string()));
            return;
        }
    };
    let runtime_guard = runtime.enter();
    let listener = match TcpListener::from_std(std_listener) {
        Ok(listener) => listener,
        Err(error) => {
            let _ = startup.send(Err(error.to_string()));
            return;
        }
    };
    let connection_permits = Arc::new(tokio::sync::Semaphore::new(shared.limits.max_connections));
    drop(runtime_guard);
    if startup.send(Ok(())).is_err() {
        return;
    }
    runtime.block_on(serve(
        listener,
        shared,
        shutdown,
        shutdown_grace,
        connection_permits,
    ));
}

async fn serve(
    listener: TcpListener,
    shared: Arc<RunShared>,
    mut shutdown: oneshot::Receiver<()>,
    shutdown_grace: Duration,
    connection_permits: Arc<tokio::sync::Semaphore>,
) {
    let mut builder = ConnectionBuilder::new(TokioExecutor::new());
    let parser_header_limit = shared
        .limits
        .max_request_header_bytes
        .saturating_add(shared.limits.max_request_target_bytes)
        .saturating_add(shared.limits.max_request_headers.saturating_mul(32))
        .max(8 * 1024);
    {
        let mut http1 = builder.http1();
        http1
            .timer(TokioTimer::new())
            .header_read_timeout(shared.limits.request_timeout)
            .max_buf_size(parser_header_limit);
        if shared.limits.max_request_headers > 100 {
            http1.max_headers(shared.limits.max_request_headers);
        }
    }
    builder
        .http2()
        .max_header_list_size(parser_header_limit.min(u32::MAX as usize) as u32);
    let graceful = GracefulShutdown::new();

    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                let Ok((stream, remote_addr)) = accepted else {
                    if shared.accepting.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        continue;
                    }
                    break;
                };
                let Ok(connection_permit) = connection_permits.clone().try_acquire_owned() else {
                    shared.stats.rejected_connections.fetch_add(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                };
                shared.stats.accepted_connections.fetch_add(1, Ordering::Relaxed);
                shared.stats.active_connections.fetch_add(1, Ordering::Relaxed);
                let request_shared = shared.clone();
                let service = service_fn(move |request| {
                    handle_request(request, remote_addr, request_shared.clone())
                });
                let connection = builder
                    .serve_connection_with_upgrades(TokioIo::new(stream), service)
                    .into_owned();
                let connection = graceful.watch(connection);
                let active_connection = ActiveConnectionGuard {
                    stats: shared.stats.clone(),
                };
                tokio::spawn(async move {
                    let _active_connection = active_connection;
                    let _connection_permit = connection_permit;
                    if let Err(error) = connection.await {
                        tracing::debug!(%remote_addr, %error, "HTTP connection closed with an error");
                    }
                });
            }
        }
    }

    shared.accepting.store(false, Ordering::Release);
    drop(listener);
    if tokio::time::timeout(shutdown_grace, graceful.shutdown())
        .await
        .is_err()
    {
        shared.abort_all();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    shared.abort_all();
}

async fn handle_request(
    request: Request<Incoming>,
    remote_addr: SocketAddr,
    shared: Arc<RunShared>,
) -> Result<HttpResult, Infallible> {
    shared
        .stats
        .received_requests
        .fetch_add(1, Ordering::Relaxed);
    let method = request.method().clone();
    let canonical_path = match CanonicalPath::parse(request.uri().path()) {
        Ok(path) => path,
        Err(()) => {
            return Ok(reject(
                &shared,
                StatusCode::BAD_REQUEST,
                "request path is malformed",
            ));
        }
    };
    if let Some(operational_route) = canonical_path.operational_route() {
        return Ok(built_in_response(&method, operational_route, &shared));
    }
    if !shared.accepting.load(Ordering::Acquire) {
        shared
            .stats
            .rejected_requests
            .fetch_add(1, Ordering::Relaxed);
        return Ok(plain_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "server is draining",
        ));
    }
    if !shared.begin_request() {
        return Ok(plain_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "request concurrency limit reached",
        ));
    }
    let _active_request = ActiveRequestGuard {
        shared: shared.clone(),
    };

    let response = handle_admitted_request(request, remote_addr, canonical_path, &shared).await;
    Ok(response)
}

async fn handle_admitted_request(
    request: Request<Incoming>,
    remote_addr: SocketAddr,
    canonical_path: CanonicalPath,
    shared: &Arc<RunShared>,
) -> HttpResult {
    let deadline = tokio::time::Instant::now() + shared.limits.request_timeout;
    let method = request.method().clone();
    let target = request.uri().path_and_query().map_or_else(
        || request.uri().path().to_owned(),
        |value| value.as_str().to_owned(),
    );
    if target.len() > shared.limits.max_request_target_bytes {
        return reject(
            shared,
            StatusCode::URI_TOO_LONG,
            "request target is too large",
        );
    }
    let headers = request.headers().clone();
    if headers.len() > shared.limits.max_request_headers
        || header_bytes(&headers) > shared.limits.max_request_header_bytes
    {
        return reject(
            shared,
            StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE,
            "request headers are too large",
        );
    }
    let declared_body_bytes = declared_content_length(&headers);
    if declared_body_bytes.is_some_and(|length| length > shared.limits.max_request_body_bytes) {
        return reject(
            shared,
            StatusCode::PAYLOAD_TOO_LARGE,
            "request body is too large",
        );
    }

    let (route_id, execution, params) = match shared.routes.resolve(&method, &canonical_path) {
        Resolution::Match(route, params) => (route.id, route.execution, params),
        Resolution::MethodNotAllowed(methods) => {
            let allow = methods
                .iter()
                .map(Method::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let mut response = reject(shared, StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
            if let Ok(value) = HeaderValue::from_str(&allow) {
                response.headers_mut().insert(ALLOW, value);
            }
            return response;
        }
        Resolution::NotFound => {
            return reject(shared, StatusCode::NOT_FOUND, "route not found");
        }
    };

    let metadata_cost = request_metadata_cost(&method, &target, remote_addr, &headers, &params);
    let mut ingress = shared.ingress.reservation();
    if !ingress.try_grow(metadata_cost)
        || declared_body_bytes.is_some_and(|bytes| !ingress.try_grow(bytes))
    {
        return reject(
            shared,
            StatusCode::SERVICE_UNAVAILABLE,
            "pending request byte limit reached",
        );
    }

    let body = match tokio::time::timeout_at(
        deadline,
        read_body(
            request.into_body(),
            shared.limits.max_request_body_bytes,
            &mut ingress,
            declared_body_bytes.unwrap_or(0),
        ),
    )
    .await
    {
        Ok(Ok(body)) => body,
        Ok(Err(BodyReadError::TooLarge)) => {
            return reject(
                shared,
                StatusCode::PAYLOAD_TOO_LARGE,
                "request body is too large",
            );
        }
        Ok(Err(BodyReadError::Backpressure)) => {
            return reject(
                shared,
                StatusCode::SERVICE_UNAVAILABLE,
                "pending request byte limit reached",
            );
        }
        Ok(Err(BodyReadError::Invalid)) => {
            return reject(shared, StatusCode::BAD_REQUEST, "invalid request body");
        }
        Err(_) => {
            shared
                .stats
                .timed_out_requests
                .fetch_add(1, Ordering::Relaxed);
            return plain_response(StatusCode::REQUEST_TIMEOUT, "request body timed out");
        }
    };
    let cost = metadata_cost
        .checked_add(body.len())
        .expect("accepted ingress cost must fit usize");
    ingress.shrink_to(cost);
    debug_assert_eq!(ingress.bytes(), cost);
    let (request_id, receiver) = match shared.enqueue(
        HttpRequestDraft {
            route_id,
            execution,
            method,
            target,
            remote_addr,
            headers,
            params,
            body,
            deadline: deadline.into_std(),
        },
        cost,
    ) {
        Ok(pending) => pending,
        Err(HttpError::Backpressure) => {
            return reject(
                shared,
                StatusCode::SERVICE_UNAVAILABLE,
                "pending request limit reached",
            );
        }
        Err(error) => {
            tracing::error!(%error, "failed to enqueue HTTP request");
            return reject(
                shared,
                StatusCode::INTERNAL_SERVER_ERROR,
                "request could not be scheduled",
            );
        }
    };
    let _pending_request = PendingRequestGuard {
        shared: shared.clone(),
        request_id,
        cost,
        _ingress: ingress,
    };

    let response = match tokio::time::timeout_at(deadline, receiver).await {
        Ok(Ok(response)) => {
            shared
                .stats
                .completed_requests
                .fetch_add(1, Ordering::Relaxed);
            shared
                .stats
                .response_bytes
                .fetch_add(response.body.len() as u64, Ordering::Relaxed);
            into_hyper_response(response)
        }
        Ok(Err(_)) => service_unavailable_hyper_response(),
        Err(_) => {
            shared
                .stats
                .timed_out_requests
                .fetch_add(1, Ordering::Relaxed);
            plain_response(StatusCode::GATEWAY_TIMEOUT, "request handler timed out")
        }
    };
    response
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyReadError {
    Invalid,
    TooLarge,
    Backpressure,
}

async fn read_body(
    mut body: Incoming,
    max_bytes: usize,
    ingress: &mut IngressReservation,
    pre_reserved_body_bytes: usize,
) -> Result<Bytes, BodyReadError> {
    let mut bytes = BytesMut::new();
    let mut accounted_body_bytes = pre_reserved_body_bytes;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| BodyReadError::Invalid)?;
        if let Ok(data) = frame.into_data() {
            let Some(total) = bytes.len().checked_add(data.len()) else {
                return Err(BodyReadError::TooLarge);
            };
            if total > max_bytes {
                return Err(BodyReadError::TooLarge);
            }
            if total > accounted_body_bytes {
                let additional = total - accounted_body_bytes;
                if !ingress.try_grow(additional) {
                    return Err(BodyReadError::Backpressure);
                }
                accounted_body_bytes = total;
            }
            bytes.extend_from_slice(&data);
        }
    }
    Ok(bytes.freeze())
}

fn built_in_response(method: &Method, route: OperationalRoute, shared: &RunShared) -> HttpResult {
    if *method != Method::GET {
        let mut response = plain_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static("GET"));
        return response;
    }
    match route {
        OperationalRoute::Live => plain_response(StatusCode::OK, "live"),
        OperationalRoute::Ready
            if shared.accepting.load(Ordering::Acquire) && shared.ready.load(Ordering::Acquire) =>
        {
            plain_response(StatusCode::OK, "ready")
        }
        OperationalRoute::Ready => plain_response(StatusCode::SERVICE_UNAVAILABLE, "not ready"),
        OperationalRoute::Metrics => {
            let stats = shared.stats.snapshot();
            let body = format_metrics(stats);
            let mut response = plain_response(StatusCode::OK, &body);
            response.headers_mut().insert(
                CONTENT_TYPE,
                HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
            );
            response
        }
    }
}

fn reject(shared: &RunShared, status: StatusCode, message: &str) -> HttpResult {
    shared
        .stats
        .rejected_requests
        .fetch_add(1, Ordering::Relaxed);
    plain_response(status, message)
}

fn plain_response(status: StatusCode, message: &str) -> HttpResult {
    let bytes = Bytes::copy_from_slice(message.as_bytes());
    let mut response = Response::new(Full::new(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn service_unavailable_response() -> HttpResponse {
    HttpResponse::new(StatusCode::SERVICE_UNAVAILABLE, "server is draining")
}

fn service_unavailable_hyper_response() -> HttpResult {
    into_hyper_response(service_unavailable_response())
}

fn into_hyper_response(response: HttpResponse) -> HttpResult {
    let mut result = Response::new(Full::new(response.body));
    *result.status_mut() = response.status;
    *result.headers_mut() = response.headers;
    result
}

fn validate_response(limits: &HttpLimits, response: &HttpResponse) -> Result<(), HttpError> {
    if response.status.is_informational() {
        return Err(HttpError::InvalidResponse(
            "informational statuses cannot be a final handler response".to_owned(),
        ));
    }
    if matches!(
        response.status,
        StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED
    ) && !response.body.is_empty()
    {
        return Err(HttpError::InvalidResponse(format!(
            "status {} cannot carry a response body",
            response.status
        )));
    }
    if response.headers.len() > limits.max_response_headers {
        return Err(HttpError::InvalidResponse(format!(
            "response has more than {} headers",
            limits.max_response_headers
        )));
    }
    if header_bytes(&response.headers) > limits.max_response_header_bytes {
        return Err(HttpError::InvalidResponse(format!(
            "response headers exceed {} bytes",
            limits.max_response_header_bytes
        )));
    }
    if response.body.len() > limits.max_response_body_bytes {
        return Err(HttpError::InvalidResponse(format!(
            "response body exceeds {} bytes",
            limits.max_response_body_bytes
        )));
    }
    for name in [
        "connection",
        "content-length",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        if response.headers.contains_key(name) {
            return Err(HttpError::InvalidResponse(format!(
                "{name} is owned by the HTTP server"
            )));
        }
    }
    Ok(())
}

fn declared_content_length(headers: &HeaderMap) -> Option<usize> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}

fn header_bytes(headers: &HeaderMap) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.as_str().len().saturating_add(value.as_bytes().len()))
        .sum()
}

fn request_metadata_cost(
    method: &Method,
    target: &str,
    remote_addr: SocketAddr,
    headers: &HeaderMap,
    params: &[RouteParam],
) -> usize {
    method
        .as_str()
        .len()
        .saturating_add(target.len())
        .saturating_add(remote_addr.to_string().len())
        .saturating_add(header_bytes(headers))
        .saturating_add(
            params
                .iter()
                .map(|param| param.name.len().saturating_add(param.value.len()))
                .sum::<usize>(),
        )
}

fn format_metrics(stats: HttpStats) -> String {
    format!(
        concat!(
            "acacia_http_accepted_connections_total {}\n",
            "acacia_http_active_connections {}\n",
            "acacia_http_rejected_connections_total {}\n",
            "acacia_http_received_requests_total {}\n",
            "acacia_http_accepted_requests_total {}\n",
            "acacia_http_completed_requests_total {}\n",
            "acacia_http_rejected_requests_total {}\n",
            "acacia_http_timed_out_requests_total {}\n",
            "acacia_http_aborted_requests_total {}\n",
            "acacia_http_active_requests {}\n",
            "acacia_http_pending_requests {}\n",
            "acacia_http_pending_bytes {}\n",
            "acacia_http_queued_requests {}\n"
        ),
        stats.accepted_connections,
        stats.active_connections,
        stats.rejected_connections,
        stats.received_requests,
        stats.accepted_requests,
        stats.completed_requests,
        stats.rejected_requests,
        stats.timed_out_requests,
        stats.aborted_requests,
        stats.active_requests,
        stats.pending_requests,
        stats.pending_bytes,
        stats.queued_requests,
    )
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_is_inert_until_start() {
        let mut app = App::new();
        app.add_plugin(HttpPlugin::new());
        let server = app.world.resource::<HttpServer>();
        assert_eq!(server.status().state, HttpServerState::Stopped);
    }

    #[test]
    fn response_limits_reject_transport_owned_headers() {
        let mut response = HttpResponse::new(StatusCode::OK, "hello");
        response
            .headers
            .insert(CONTENT_LENGTH, HeaderValue::from_static("5"));
        assert!(matches!(
            validate_response(&HttpLimits::default(), &response),
            Err(HttpError::InvalidResponse(_))
        ));

        response.headers.remove(CONTENT_LENGTH);
        response
            .headers
            .insert(http::header::CONNECTION, HeaderValue::from_static("close"));
        assert!(matches!(
            validate_response(&HttpLimits::default(), &response),
            Err(HttpError::InvalidResponse(_))
        ));
    }
}
