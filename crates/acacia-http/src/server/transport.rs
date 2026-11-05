use std::convert::Infallible;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc as std_mpsc};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use http::header::{ALLOW, CONTENT_LENGTH};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_body_util::BodyExt;
use hyper::Request;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder as ConnectionBuilder;
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::HttpError;
use crate::route::{CanonicalPath, Resolution, RouteParam};

use super::bridge::{HttpRequestDraft, IngressReservation, RunShared, StatsAtomic};
use super::response::{
    HttpResult, built_in_response, header_bytes, into_hyper_response, plain_response, reject,
    service_unavailable_hyper_response,
};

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

pub(super) fn server_thread_main(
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

fn declared_content_length(headers: &HeaderMap) -> Option<usize> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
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
