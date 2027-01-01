use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use acacia_http_server::{
    ExecutionKind, HttpResponse, HttpServer, HttpServerError, HttpServerOptions, Method, StatusCode,
};

use crate::common;

async fn raw_request(
    address: std::net::SocketAddr,
    method: &'static str,
    target: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: &'static [u8],
) -> common::RawResponse {
    tokio::task::spawn_blocking(move || common::request(address, method, target, &headers, body))
        .await
        .unwrap()
}

async fn wait_for_request(server: &HttpServer) -> acacia_http_server::ServerHttpRequest {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(request) = server.try_next_request().unwrap() {
            return request;
        }
        assert!(Instant::now() < deadline, "request did not reach the bridge");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn wait_for_stats(
    server: &HttpServer,
    predicate: impl Fn(acacia_http_server::HttpStats) -> bool,
) -> acacia_http_server::HttpStats {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let stats = server.stats();
        if predicate(stats) {
            return stats;
        }
        assert!(Instant::now() < deadline, "HTTP stats did not converge");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn test_config() -> HttpServerOptions {
    let mut config = HttpServerOptions::new((std::net::Ipv4Addr::LOCALHOST, 0).into());
    config.limits.request_timeout = Duration::from_secs(2);
    config.shutdown_grace = Duration::from_millis(500);
    config
}

#[tokio::test]
async fn ephemeral_round_trip_and_operations_endpoints() {
    let server = HttpServer::new();
    let route = server
        .register_route(Method::POST, "/sessions/{session_id}".to_owned(), ExecutionKind::World)
        .unwrap();
    let started = server.start(test_config()).unwrap();
    let live = raw_request(started.bound_addr, "GET", "/health/live", vec![], b"").await;
    assert_eq!(live.status, StatusCode::OK.as_u16());

    let not_ready = raw_request(started.bound_addr, "GET", "/health/ready", vec![], b"").await;
    assert_eq!(not_ready.status, StatusCode::SERVICE_UNAVAILABLE.as_u16());
    server.set_ready(true).unwrap();
    let ready = raw_request(started.bound_addr, "GET", "/health/ready", vec![], b"").await;
    assert_eq!(ready.status, StatusCode::OK.as_u16());

    let address = started.bound_addr;
    let response_task = tokio::task::spawn_blocking(move || {
        common::request(
            address,
            "POST",
            "/sessions/arena-7?region=ap",
            &[("x-request-id", "round-trip")],
            b"payload",
        )
    });
    let request = wait_for_request(&server).await;
    assert_eq!(request.route_id, route);
    assert_eq!(request.execution, ExecutionKind::World);
    assert_eq!(request.params[0].name, "session_id");
    assert_eq!(request.params[0].value, "arena-7");
    assert_eq!(request.body, b"payload");
    assert_eq!(request.target, "/sessions/arena-7?region=ap");
    server
        .complete(
            request.generation,
            request.request_id,
            HttpResponse::json(StatusCode::CREATED, r#"{"accepted":true}"#),
        )
        .unwrap();
    let response = response_task.await.unwrap();
    assert_eq!(response.status, StatusCode::CREATED.as_u16());
    assert_eq!(response.body, br#"{"accepted":true}"#);
    assert!(response.headers.contains("application/json"));
    let mut aborted = [acacia_http_server::RequestAborted::default(); 1];
    assert_eq!(
        acacia_http_server::engine::drain_aborted_requests(&server, &mut aborted).unwrap(),
        0
    );

    let metrics = raw_request(started.bound_addr, "GET", "/metrics", vec![], b"").await;
    let metrics = String::from_utf8(metrics.body).unwrap();
    assert!(metrics.contains("acacia_http_completed_requests_total 1"));
    assert!(server.stats().completed_requests >= 1);
    server.stop().unwrap();
}

#[tokio::test]
async fn timeout_removes_an_unclaimed_request() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/slow", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.request_timeout = Duration::from_millis(80);
    let started = server.start(config).unwrap();

    let response = raw_request(started.bound_addr, "GET", "/slow", vec![], b"").await;
    assert_eq!(response.status, StatusCode::GATEWAY_TIMEOUT.as_u16());
    assert!(server.try_next_request().unwrap().is_none());
    let mut aborted = [acacia_http_server::RequestAborted::default(); 1];
    assert_eq!(
        acacia_http_server::engine::drain_aborted_requests(&server, &mut aborted).unwrap(),
        0
    );
    assert_eq!(server.stats().timed_out_requests, 1);
    server.stop().unwrap();
}

#[tokio::test]
async fn claimed_timeout_emits_one_batched_abort_notification() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/claimed-slow", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.request_timeout = Duration::from_millis(80);
    let started = server.start(config).unwrap();

    let response_task =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/claimed-slow", &[], b""));
    let request = wait_for_request(&server).await;
    let response = response_task.await.unwrap();
    assert_eq!(response.status, StatusCode::GATEWAY_TIMEOUT.as_u16());

    let mut aborted = [acacia_http_server::RequestAborted::default(); 2];
    assert_eq!(
        acacia_http_server::engine::drain_aborted_requests(&server, &mut aborted).unwrap(),
        1
    );
    assert_eq!(aborted[0].generation, request.generation);
    assert_eq!(aborted[0].request_id, request.request_id);
    assert_eq!(
        acacia_http_server::engine::drain_aborted_requests(&server, &mut aborted).unwrap(),
        0
    );
    server.stop().unwrap();
}

#[tokio::test]
async fn undrained_aborts_backpressure_claims_without_dropping_records() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/abort-capacity", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.max_pending_requests = 1;
    config.limits.request_timeout = Duration::from_millis(300);
    let started = server.start(config).unwrap();

    let first_response =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/abort-capacity", &[], b""));
    let first = wait_for_request(&server).await;
    assert_eq!(
        first_response.await.unwrap().status,
        StatusCode::GATEWAY_TIMEOUT.as_u16()
    );

    let second_response =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/abort-capacity", &[], b""));
    let probe_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if acacia_http_server::engine::request_probe(&server).unwrap().is_some() {
            break;
        }
        assert!(
            Instant::now() < probe_deadline,
            "second request did not reach the bridge"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(matches!(server.try_next_request(), Err(HttpServerError::Backpressure)));

    let mut aborted = [acacia_http_server::RequestAborted::default(); 1];
    assert_eq!(
        acacia_http_server::engine::drain_aborted_requests(&server, &mut aborted).unwrap(),
        1
    );
    assert_eq!(aborted[0].request_id, first.request_id);

    let second = server
        .try_next_request()
        .unwrap()
        .expect("claim succeeds after draining abort capacity");
    server
        .complete(
            second.generation,
            second.request_id,
            HttpResponse::new(StatusCode::OK, "completed"),
        )
        .unwrap();
    assert_eq!(second_response.await.unwrap().status, StatusCode::OK.as_u16());
    assert_eq!(
        acacia_http_server::engine::drain_aborted_requests(&server, &mut aborted).unwrap(),
        0
    );
    server.stop().unwrap();
}

#[tokio::test]
async fn encoded_operational_routes_cannot_alias_user_routes() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/{*path}", ExecutionKind::Service)
        .unwrap();
    let started = server.start(test_config()).unwrap();
    server.set_ready(true).unwrap();

    let live = raw_request(started.bound_addr, "GET", "/%68ealth/live", vec![], b"").await;
    assert_eq!(live.status, StatusCode::OK.as_u16());
    assert_eq!(live.body, b"live");
    let ready = raw_request(started.bound_addr, "GET", "/health/%72eady", vec![], b"").await;
    assert_eq!(ready.status, StatusCode::OK.as_u16());
    assert_eq!(ready.body, b"ready");
    let metrics = raw_request(started.bound_addr, "GET", "/%6detrics", vec![], b"").await;
    assert_eq!(metrics.status, StatusCode::OK.as_u16());
    assert!(
        String::from_utf8(metrics.body)
            .unwrap()
            .contains("acacia_http_received_requests_total")
    );
    let encoded_separator = raw_request(started.bound_addr, "GET", "/health%2Flive", vec![], b"").await;
    assert_eq!(encoded_separator.status, StatusCode::BAD_REQUEST.as_u16());
    assert!(server.try_next_request().unwrap().is_none());
    server.stop().unwrap();
}

#[tokio::test]
async fn request_target_header_and_body_limits_reject_before_the_bridge() {
    let server = HttpServer::new();
    server
        .register_route(Method::POST, "/bounded", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.max_request_target_bytes = 16;
    config.limits.max_request_headers = 3;
    config.limits.max_request_header_bytes = 256;
    config.limits.max_request_body_bytes = 4;
    let started = server.start(config).unwrap();

    let target = raw_request(started.bound_addr, "POST", "/bounded/target-is-too-long", vec![], b"").await;
    assert_eq!(target.status, StatusCode::URI_TOO_LONG.as_u16());

    let headers = raw_request(started.bound_addr, "POST", "/bounded", vec![("x-extra", "value")], b"").await;
    assert_eq!(headers.status, StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE.as_u16());

    let body = raw_request(started.bound_addr, "POST", "/bounded", vec![], b"oversized").await;
    assert_eq!(body.status, StatusCode::PAYLOAD_TOO_LARGE.as_u16());
    assert!(server.try_next_request().unwrap().is_none());
    server.stop().unwrap();
}

#[tokio::test]
async fn streaming_bodies_reserve_pending_bytes_before_enqueue_and_release_on_disconnect() {
    let server = HttpServer::new();
    server
        .register_route(Method::POST, "/ingress", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.max_request_body_bytes = 2 * 1024;
    config.limits.max_pending_bytes = 1_400;
    let started = server.start(config).unwrap();

    let mut streaming = TcpStream::connect(started.bound_addr).unwrap();
    streaming
        .write_all(b"POST /ingress HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n400\r\n")
        .unwrap();
    streaming.write_all(&[b'x'; 1024]).unwrap();
    streaming.write_all(b"\r\n").unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;

    let saturated = raw_request(started.bound_addr, "POST", "/ingress", vec![], &[b'y'; 512]).await;
    assert_eq!(saturated.status, StatusCode::SERVICE_UNAVAILABLE.as_u16());
    assert!(server.try_next_request().unwrap().is_none());

    drop(streaming);
    wait_for_stats(&server, |stats| stats.active_requests == 0).await;

    let recovered =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "POST", "/ingress", &[], &[b'z'; 512]));
    let request = wait_for_request(&server).await;
    server
        .complete(
            request.generation,
            request.request_id,
            HttpResponse::new(StatusCode::OK, "recovered"),
        )
        .unwrap();
    assert_eq!(recovered.await.unwrap().status, StatusCode::OK.as_u16());
    server.stop().unwrap();
}

#[tokio::test]
async fn restart_rejects_stale_completion() {
    let server = HttpServer::new();
    let route = server
        .register_route(Method::GET, "/generation", ExecutionKind::Service)
        .unwrap();
    let first = server.start(test_config()).unwrap();
    assert!(matches!(
        server.register_route(Method::GET, "/generation", ExecutionKind::Service),
        Err(HttpServerError::AlreadyRunning)
    ));
    server.stop().unwrap();
    let rewired = server
        .register_route(Method::GET, "/generation", ExecutionKind::Service)
        .unwrap();
    assert_eq!(rewired, route);
    let second = server.start(test_config()).unwrap();
    assert!(second.generation > first.generation);
    assert!(matches!(
        server.complete(first.generation, 1, HttpResponse::new(StatusCode::OK, "stale")),
        Err(HttpServerError::StaleCompletion)
    ));
    server.stop().unwrap();
}

#[tokio::test]
async fn clearing_routes_replaces_the_next_run_route_snapshot() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/old", ExecutionKind::Service)
        .unwrap();
    server.clear_routes().unwrap();
    let replacement = server
        .register_route(Method::GET, "/new", ExecutionKind::Service)
        .unwrap();
    assert_eq!(replacement.0, 1);

    let started = server.start(test_config()).unwrap();
    assert!(matches!(server.clear_routes(), Err(HttpServerError::AlreadyRunning)));
    let old = raw_request(started.bound_addr, "GET", "/old", vec![], b"").await;
    assert_eq!(old.status, StatusCode::NOT_FOUND.as_u16());

    let address = started.bound_addr;
    let response_task = tokio::task::spawn_blocking(move || common::request(address, "GET", "/new", &[], b""));
    let request = wait_for_request(&server).await;
    assert_eq!(request.route_id, replacement);
    server
        .complete(
            request.generation,
            request.request_id,
            HttpResponse::new(StatusCode::OK, "replacement"),
        )
        .unwrap();
    assert_eq!(response_task.await.unwrap().body, b"replacement");
    server.stop().unwrap();
}

#[test]
fn successful_start_clears_a_reported_fatal_service_error() {
    let server = HttpServer::new();
    server.report_fatal_error("bind failed");
    assert_eq!(server.fatal_error().as_deref(), Some("bind failed"));
    server.start(test_config()).unwrap();
    assert!(server.fatal_error().is_none());
    server.stop().unwrap();
}

#[test]
fn bind_failure_is_synchronous_and_the_server_can_retry() {
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_address = occupied.local_addr().unwrap();
    let server = HttpServer::new();
    let mut config = test_config();
    config.bind_addr = occupied_address;

    assert!(matches!(server.start(config.clone()), Err(HttpServerError::Bind(_))));
    assert_eq!(server.status().state, acacia_http_server::HttpServerState::Stopped);
    assert!(server.status().bound_addr.is_none());

    drop(occupied);
    server.start(config).unwrap();
    server.stop().unwrap();
}

#[test]
fn connection_limit_above_the_runtime_ceiling_is_rejected_before_start() {
    let server = HttpServer::new();
    let mut config = test_config();
    config.limits.max_connections = tokio::sync::Semaphore::MAX_PERMITS
        .checked_add(1)
        .expect("Tokio semaphore ceiling leaves room for an invalid value");

    assert!(matches!(server.start(config), Err(HttpServerError::InvalidConfig(_))));
    assert_eq!(server.status().state, acacia_http_server::HttpServerState::Stopped);
}

#[tokio::test]
async fn concurrent_stop_callers_cannot_publish_stopped_before_join() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/hold", ExecutionKind::Service)
        .unwrap();
    let started = server.start(test_config()).unwrap();
    let response_task =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/hold", &[], b""));
    let request = wait_for_request(&server).await;

    let first_server = server.clone();
    let first_stop = std::thread::spawn(move || first_server.stop());
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.status().state != acacia_http_server::HttpServerState::Stopping {
        assert!(Instant::now() < deadline, "server did not begin stopping");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let second_server = server.clone();
    let second_stop = std::thread::spawn(move || second_server.stop());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(server.status().state, acacia_http_server::HttpServerState::Stopping);

    server
        .complete(
            request.generation,
            request.request_id,
            HttpResponse::new(StatusCode::OK, "released"),
        )
        .unwrap();
    assert_eq!(response_task.await.unwrap().status, StatusCode::OK.as_u16());
    first_stop.join().unwrap().unwrap();
    second_stop.join().unwrap().unwrap();
    assert_eq!(server.status().state, acacia_http_server::HttpServerState::Stopped);
}

#[tokio::test]
async fn stop_drains_a_managed_response_within_the_grace_period() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/drain", ExecutionKind::Service)
        .unwrap();
    let started = server.start(test_config()).unwrap();
    let response_task =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/drain", &[], b""));
    let request = wait_for_request(&server).await;

    server.begin_stop().unwrap();
    server.begin_stop().unwrap();
    assert_eq!(server.status().state, acacia_http_server::HttpServerState::Stopping);
    assert!(!server.status().ready);
    assert!(matches!(server.set_ready(true), Err(HttpServerError::NotRunning)));
    assert!(!server.status().ready);
    server
        .complete(
            request.generation,
            request.request_id,
            HttpResponse::new(StatusCode::OK, "drained"),
        )
        .unwrap();
    assert_eq!(response_task.await.unwrap().body, b"drained");
    server.stop().unwrap();
}

#[tokio::test]
async fn forced_stop_clears_all_instantaneous_gauges() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/forced", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.request_timeout = Duration::from_secs(5);
    config.shutdown_grace = Duration::from_millis(1);
    let started = server.start(config).unwrap();
    let response_task =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/forced", &[], b""));
    let _request = wait_for_request(&server).await;
    let before = server.stats();
    assert_eq!(before.active_connections, 1);
    assert_eq!(before.active_requests, 1);
    assert_eq!(before.pending_requests, 1);

    server.stop().unwrap();
    let response = response_task.await.unwrap();
    assert_eq!(response.status, StatusCode::SERVICE_UNAVAILABLE.as_u16());
    let after = server.stats();
    assert_eq!(after.active_connections, 0);
    assert_eq!(after.active_requests, 0);
    assert_eq!(after.pending_requests, 0);
    assert_eq!(after.pending_bytes, 0);
    assert_eq!(after.queued_requests, 0);
    assert!(after.aborted_requests >= 1);
}

#[tokio::test]
async fn operational_endpoints_bypass_request_saturation() {
    let server = HttpServer::new();
    server
        .register_route(Method::GET, "/occupied", ExecutionKind::Service)
        .unwrap();
    let mut config = test_config();
    config.limits.max_connections = 4;
    config.limits.max_concurrent_requests = 1;
    let started = server.start(config).unwrap();

    let occupied =
        tokio::task::spawn_blocking(move || common::request(started.bound_addr, "GET", "/occupied", &[], b""));
    let request = wait_for_request(&server).await;
    assert_eq!(server.stats().active_requests, 1);

    let live = raw_request(started.bound_addr, "GET", "/health/live", vec![], b"").await;
    assert_eq!(live.status, StatusCode::OK.as_u16());
    let metrics = raw_request(started.bound_addr, "GET", "/metrics", vec![], b"").await;
    assert_eq!(metrics.status, StatusCode::OK.as_u16());

    server
        .complete(
            request.generation,
            request.request_id,
            HttpResponse::new(StatusCode::OK, "released"),
        )
        .unwrap();
    assert_eq!(occupied.await.unwrap().status, StatusCode::OK.as_u16());
    server.stop().unwrap();
}

#[tokio::test]
async fn connection_ceiling_rejects_excess_sockets_and_recovers() {
    let server = HttpServer::new();
    let mut config = test_config();
    config.limits.max_connections = 1;
    let started = server.start(config).unwrap();

    let first = TcpStream::connect(started.bound_addr).unwrap();
    wait_for_stats(&server, |stats| stats.active_connections == 1).await;

    let second = TcpStream::connect(started.bound_addr).unwrap();
    let stats = wait_for_stats(&server, |stats| stats.rejected_connections == 1).await;
    assert_eq!(stats.accepted_connections, 1);
    assert_eq!(stats.active_connections, 1);
    drop(second);

    drop(first);
    wait_for_stats(&server, |stats| stats.active_connections == 0).await;
    let live = raw_request(started.bound_addr, "GET", "/health/live", vec![], b"").await;
    assert_eq!(live.status, StatusCode::OK.as_u16());
    server.stop().unwrap();
}
