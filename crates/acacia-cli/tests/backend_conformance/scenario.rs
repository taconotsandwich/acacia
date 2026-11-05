use std::{
    fs,
    io::Write,
    net::{Shutdown, SocketAddr, TcpStream},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

use super::{
    http::{http_request, metric_value, try_http_request, wait_for_status},
    process::ProcessGuard,
    support::{Transport, free_network_port_except, free_service_ports},
};

const CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_CLIENT ";
const RUNTIME_CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT ";
const PROCESS_TIMEOUT: Duration = Duration::from_secs(75);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const PORT_BIND_ATTEMPTS: usize = 8;

pub(super) fn require_virtual_display_wrapper() {
    let status = Command::new("xvfb-run")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("backend conformance requires xvfb-run");
    assert!(status.success(), "xvfb-run preflight failed: {status}");
}

pub(super) fn run_transport_scenario(
    transport: Transport,
    client_executable: &Path,
    server_executable: &Path,
    staging_root: &Path,
    iterations: usize,
    soak_seconds: u64,
) {
    let scenario_dir = staging_root.join(transport.name());
    fs::create_dir_all(&scenario_dir).expect("create scenario log directory");
    let server_working_dir = server_executable
        .parent()
        .expect("server working directory");
    let client_working_dir = client_executable
        .parent()
        .expect("client working directory");
    let (mut server, http_port, network_port) = spawn_server_with_retry(
        transport,
        server_executable,
        server_working_dir,
        &scenario_dir,
        "server",
        None,
    );
    let base_url = format!("http://127.0.0.1:{http_port}");

    let initial_ready = http_request(http_port, "GET", "/health/ready", b"");
    assert_eq!(
        initial_ready.status,
        503,
        "readiness must remain closed during startup\n{}",
        server.logs()
    );
    request_readiness(http_port);
    wait_for_status(http_port, "/health/ready", 200, STARTUP_TIMEOUT);

    let first = spawn_client(
        client_executable,
        client_working_dir,
        &scenario_dir,
        "client-1",
        transport,
        &base_url,
        network_port,
        0xA11CE001,
        iterations,
        soak_seconds,
    );
    let second = spawn_client(
        client_executable,
        client_working_dir,
        &scenario_dir,
        "client-2",
        transport,
        &base_url,
        network_port,
        0xA11CE002,
        iterations,
        soak_seconds,
    );
    let first_result = wait_for_client(first, iterations, soak_seconds);
    let second_result = wait_for_client(second, iterations, soak_seconds);
    assert_ne!(
        first_result["Subject"], second_result["Subject"],
        "clients must receive distinct authenticated subjects"
    );

    let state = http_request(http_port, "GET", "/state", b"");
    assert_eq!(state.status, 200, "state route failed: {}", state.text());
    let state = state.json();
    assert_eq!(state["AuthenticatedSubjects"].as_u64(), Some(4));
    assert_eq!(state["ReadyClients"].as_u64(), Some(2));
    assert_eq!(state["AuthenticationFailures"].as_u64(), Some(0));
    assert_eq!(state["EngineEventsDropped"].as_u64(), Some(0));
    assert_eq!(state["ManagedEventsDropped"].as_u64(), Some(0));

    assert_runtime_client_facade(
        client_executable,
        client_working_dir,
        &scenario_dir,
        transport,
        &base_url,
        network_port,
        0xA11CE003,
    );
    assert_runtime_client_state(http_port);

    assert_request_cancellation(http_port);
    assert_world_backpressure(http_port);
    assert_metrics_settle(http_port);
    assert_http_restart(http_port);
    assert_port_conflict(
        transport,
        http_port,
        server_executable,
        server_working_dir,
        &scenario_dir,
    );

    let status = server.terminate(Duration::from_secs(10));
    assert!(
        status.success(),
        "server did not shut down cleanly: {status}\n{}",
        server.logs()
    );

    let (mut relaunched, relaunched_http_port, relaunched_network_port) = spawn_server_with_retry(
        transport,
        server_executable,
        server_working_dir,
        &scenario_dir,
        "server-relaunch",
        Some((http_port, network_port)),
    );
    assert_eq!(relaunched_http_port, http_port);
    assert_eq!(relaunched_network_port, network_port);
    let status = relaunched.terminate(Duration::from_secs(10));
    assert!(
        status.success(),
        "relaunched server did not stop cleanly: {status}\n{}",
        relaunched.logs()
    );
}

fn assert_runtime_client_state(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last_state = Value::Null;
    while Instant::now() < deadline {
        let response = http_request(port, "GET", "/state", b"");
        assert_eq!(
            response.status,
            200,
            "state route failed: {}",
            response.text()
        );
        last_state = response.json();
        if last_state["AuthenticatedSubjects"].as_u64() == Some(5)
            && last_state["ActiveConnections"].as_u64() == Some(0)
        {
            assert_eq!(last_state["ReadyClients"].as_u64(), Some(2));
            assert_eq!(last_state["AuthenticationFailures"].as_u64(), Some(0));
            assert_eq!(last_state["EngineEventsDropped"].as_u64(), Some(0));
            assert_eq!(last_state["ManagedEventsDropped"].as_u64(), Some(0));
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("runtime client state did not settle: {last_state}");
}

#[allow(clippy::too_many_arguments)]
fn spawn_client(
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    log_name: &str,
    transport: Transport,
    base_url: &str,
    network_port: u16,
    nonce: u64,
    iterations: usize,
    soak_seconds: u64,
) -> ProcessGuard {
    ProcessGuard::spawn_with_virtual_display(
        executable,
        working_dir,
        log_dir,
        log_name,
        &[
            ("ACACIA_CONFORMANCE_ROLE", "client".to_string()),
            ("ACACIA_CONFORMANCE_TRANSPORT", transport.name().to_string()),
            ("ACACIA_CONFORMANCE_HTTP_BASE", base_url.to_string()),
            ("ACACIA_CONFORMANCE_NETWORK_PORT", network_port.to_string()),
            ("ACACIA_CONFORMANCE_CLIENT_NONCE", nonce.to_string()),
            ("ACACIA_CONFORMANCE_ITERATIONS", iterations.to_string()),
            ("ACACIA_CONFORMANCE_SOAK_SECONDS", soak_seconds.to_string()),
        ],
    )
}

#[allow(clippy::too_many_arguments)]
fn assert_runtime_client_facade(
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    transport: Transport,
    base_url: &str,
    network_port: u16,
    nonce: u64,
) {
    let mut client = ProcessGuard::spawn_with_virtual_display(
        executable,
        working_dir,
        log_dir,
        "runtime-client",
        &[
            ("ACACIA_CONFORMANCE_ROLE", "runtime-client".to_string()),
            ("ACACIA_CONFORMANCE_TRANSPORT", transport.name().to_string()),
            ("ACACIA_CONFORMANCE_HTTP_BASE", base_url.to_string()),
            ("ACACIA_CONFORMANCE_NETWORK_PORT", network_port.to_string()),
            ("ACACIA_CONFORMANCE_CLIENT_NONCE", nonce.to_string()),
        ],
    );
    let status = client.wait_timeout(STARTUP_TIMEOUT).unwrap_or_else(|| {
        panic!(
            "runtime-owned Network client {} timed out\n{}",
            client.pid(),
            client.logs()
        )
    });
    assert!(
        status.success(),
        "runtime-owned Network client failed with {status}\n{}",
        client.logs()
    );
    let stdout = fs::read_to_string(&client.stdout_path).expect("read runtime client stdout");
    let marker = stdout
        .lines()
        .find_map(|line| line.strip_prefix(RUNTIME_CLIENT_RESULT_MARKER))
        .unwrap_or_else(|| panic!("runtime client result marker missing\n{}", client.logs()));
    let result: Value = serde_json::from_str(marker)
        .unwrap_or_else(|error| panic!("invalid runtime client result ({error}): {marker}"));
    for field in [
        "Succeeded",
        "RuntimePump",
        "ClientRoleObserved",
        "AuthenticatedPong",
        "Stopped",
    ] {
        assert_eq!(
            result[field].as_bool(),
            Some(true),
            "runtime client result: {result}"
        );
    }
}

fn wait_for_client(mut client: ProcessGuard, iterations: usize, soak_seconds: u64) -> Value {
    let timeout = PROCESS_TIMEOUT
        .checked_add(Duration::from_secs(soak_seconds))
        .unwrap_or(Duration::MAX)
        .min(Duration::from_secs(970));
    let status = client.wait_timeout(timeout).unwrap_or_else(|| {
        panic!(
            "client {} timed out after {timeout:?}\n{}",
            client.pid(),
            client.logs()
        )
    });
    assert!(
        status.success(),
        "client failed with {status}\n{}",
        client.logs()
    );
    let stdout = fs::read_to_string(&client.stdout_path).expect("read client stdout");
    let marker = stdout
        .lines()
        .find_map(|line| line.strip_prefix(CLIENT_RESULT_MARKER))
        .unwrap_or_else(|| panic!("client result marker missing\n{}", client.logs()));
    let result: Value = serde_json::from_str(marker)
        .unwrap_or_else(|error| panic!("invalid client result ({error}): {marker}"));
    for field in [
        "Succeeded",
        "TypedHttp",
        "ServiceInjection",
        "WorldThread",
        "BroadcastReceived",
        "ReplayRejected",
    ] {
        assert_eq!(
            result[field].as_bool(),
            Some(true),
            "client result: {result}"
        );
    }
    assert!(
        result["Pongs"].as_u64().unwrap_or(0)
            >= u64::try_from(iterations).expect("iterations fit u64"),
        "client result: {result}"
    );
    assert!(
        result["ElapsedMilliseconds"].as_u64().unwrap_or(0) >= soak_seconds.saturating_mul(1_000),
        "client ended before its {soak_seconds}s soak budget: {result}"
    );
    result
}

fn assert_request_cancellation(port: u16) {
    let before = http_request(port, "GET", "/cancel-state", b"").json();
    let started_before = before["WaitRequestsStarted"].as_u64().unwrap_or(0);
    let cancelled_before = before["CancelledRequests"].as_u64().unwrap_or(0);
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .expect("connect cancellation probe");
    stream
        .write_all(b"GET /wait HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n")
        .expect("write cancellation probe");

    let claim_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < claim_deadline {
        let state = http_request(port, "GET", "/cancel-state", b"").json();
        if state["WaitRequestsStarted"].as_u64().unwrap_or(0) > started_before {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let claimed = http_request(port, "GET", "/cancel-state", b"").json();
    assert!(
        claimed["WaitRequestsStarted"].as_u64().unwrap_or(0) > started_before,
        "the /wait handler was not claimed before disconnect"
    );
    let _ = stream.shutdown(Shutdown::Both);
    drop(stream);

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let response = http_request(port, "GET", "/cancel-state", b"");
        if response.status == 200
            && response.json()["CancelledRequests"].as_u64().unwrap_or(0) > cancelled_before
        {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("server did not observe the disconnected /wait request");
}

fn assert_world_backpressure(port: u16) {
    let request_count = 32;
    let barrier = Arc::new(Barrier::new(request_count));
    let mut workers = Vec::with_capacity(request_count);
    for _ in 0..request_count {
        let barrier = Arc::clone(&barrier);
        workers.push(thread::spawn(move || {
            barrier.wait();
            http_request(port, "POST", "/world/flood", b"").status
        }));
    }
    let statuses: Vec<u16> = workers
        .into_iter()
        .map(|worker| worker.join().expect("world flood worker"))
        .collect();
    assert!(
        statuses.contains(&429),
        "bounded world queue never applied backpressure: {statuses:?}"
    );
    assert!(
        statuses.iter().all(|status| matches!(status, 200 | 429)),
        "unexpected world flood statuses: {statuses:?}"
    );
}

fn assert_metrics_settle(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let response = http_request(port, "GET", "/metrics", b"");
        assert_eq!(response.status, 200, "metrics failed: {}", response.text());
        let metrics = response.text();
        let active = metric_value(&metrics, "acacia_http_active_requests");
        let pending = metric_value(&metrics, "acacia_http_pending_requests");
        let pending_bytes = metric_value(&metrics, "acacia_http_pending_bytes");
        let queued = metric_value(&metrics, "acacia_http_queued_requests");
        assert!(pending <= 64, "pending request limit exceeded: {pending}");
        assert!(
            pending_bytes <= 4 * 1024 * 1024,
            "pending byte limit exceeded: {pending_bytes}"
        );
        assert!(queued <= 2, "world queue limit exceeded: {queued}");
        if active == 0 && pending == 0 && pending_bytes == 0 && queued == 0 {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("HTTP metrics did not settle to zero");
}

fn assert_http_restart(port: u16) {
    let before = http_request(port, "GET", "/state", b"").json();
    let generation = before["HttpGeneration"].as_u64().expect("state generation");
    let response = http_request(port, "POST", "/control/restart", b"");
    assert_eq!(
        response.status,
        202,
        "restart request failed: {}",
        response.text()
    );

    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut saw_new_generation = false;
    while Instant::now() < deadline {
        if let Some(state) = try_http_request(port, "GET", "/state", b"") {
            if state.status == 200 {
                let state = state.json();
                if state["HttpGeneration"].as_u64().unwrap_or(0) > generation {
                    saw_new_generation = true;
                    let ready = http_request(port, "GET", "/health/ready", b"");
                    assert_eq!(
                        ready.status, 503,
                        "restarted HTTP generation opened readiness without an explicit transition"
                    );
                    break;
                }
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(saw_new_generation, "HTTP server generation did not advance");
    request_readiness(port);
    wait_for_status(port, "/health/ready", 200, STARTUP_TIMEOUT);
    assert_eq!(http_request(port, "GET", "/service", b"").status, 200);
}

fn request_readiness(port: u16) {
    let response = http_request(port, "POST", "/control/ready", b"");
    assert_eq!(
        response.status,
        202,
        "readiness transition request failed: {}",
        response.text()
    );
}

fn assert_port_conflict(
    transport: Transport,
    occupied_http_port: u16,
    server_executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
) {
    for attempt in 1..=PORT_BIND_ATTEMPTS {
        let log_name = format!("server-port-conflict-{attempt}");
        let instance_token = instance_token(transport, "server-port-conflict", attempt);
        let mut conflict = ProcessGuard::spawn(
            server_executable,
            working_dir,
            log_dir,
            &log_name,
            &server_variables(
                transport,
                occupied_http_port,
                free_network_port_except(transport, occupied_http_port),
                &instance_token,
            ),
        );
        let status = conflict.wait_timeout(STARTUP_TIMEOUT).unwrap_or_else(|| {
            panic!(
                "server with occupied HTTP port did not exit\n{}",
                conflict.logs()
            )
        });
        assert!(
            !status.success(),
            "server with occupied HTTP port unexpectedly succeeded\n{}",
            conflict.logs()
        );
        let logs = conflict.logs();
        let normalized_logs = logs.to_ascii_lowercase();
        if normalized_logs.contains("address already in use")
            && normalized_logs.contains("acacia_http_server_start")
        {
            assert!(
                !logs.contains("Aborted (core dumped)") && !logs.contains("SIGABRT"),
                "port conflict escaped containment\n{logs}"
            );
            return;
        }
        if normalized_logs.contains("address already in use") && attempt < PORT_BIND_ATTEMPTS {
            continue;
        }
        panic!(
            "server failed for an unexpected reason instead of the occupied required HTTP bind\n{logs}"
        );
    }
    unreachable!("port-conflict attempts return or panic")
}

fn spawn_server_with_retry(
    transport: Transport,
    server_executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    log_prefix: &str,
    fixed_ports: Option<(u16, u16)>,
) -> (ProcessGuard, u16, u16) {
    let mut last_failure = String::new();
    for attempt in 1..=PORT_BIND_ATTEMPTS {
        let (http_port, network_port) =
            fixed_ports.unwrap_or_else(|| free_service_ports(transport));
        let log_name = format!("{log_prefix}-{attempt}");
        let instance_token = instance_token(transport, log_prefix, attempt);
        let mut server = ProcessGuard::spawn(
            server_executable,
            working_dir,
            log_dir,
            &log_name,
            &server_variables(transport, http_port, network_port, &instance_token),
        );
        match wait_for_running_server(&mut server, http_port, &instance_token, STARTUP_TIMEOUT) {
            Ok(()) => return (server, http_port, network_port),
            Err(failure) => {
                let bind_collision = failure
                    .to_ascii_lowercase()
                    .contains("address already in use");
                last_failure = failure;
                if !bind_collision {
                    panic!("server startup failed:\n{last_failure}");
                }
            }
        }
    }
    panic!(
        "server could not acquire distinct HTTP and network ports after {PORT_BIND_ATTEMPTS} attempts:\n{last_failure}"
    )
}

fn wait_for_running_server(
    server: &mut ProcessGuard,
    http_port: u16,
    instance_token: &str,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(status) = server.try_wait() {
            return Err(format!(
                "server exited during startup with {status}\n{}",
                server.logs()
            ));
        }
        let owns_state = try_http_request(http_port, "GET", "/state", b"")
            .filter(|response| response.status == 200)
            .and_then(|response| serde_json::from_slice::<Value>(&response.body).ok())
            .and_then(|state| state["InstanceToken"].as_str().map(str::to_owned))
            .is_some_and(|token| token == instance_token);
        let live = try_http_request(http_port, "GET", "/health/live", b"")
            .is_some_and(|response| response.status == 200);
        if owns_state && live && server.try_wait().is_none() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
    Err(format!(
        "server did not expose /state on port {http_port} within {timeout:?}\n{}",
        server.logs()
    ))
}

fn instance_token(transport: Transport, prefix: &str, attempt: usize) -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock precedes the Unix epoch")
        .as_nanos();
    format!(
        "{}-{prefix}-{attempt}-{}-{timestamp}",
        transport.name(),
        std::process::id()
    )
}

fn server_variables(
    transport: Transport,
    http_port: u16,
    network_port: u16,
    instance_token: &str,
) -> Vec<(&'static str, String)> {
    vec![
        ("ACACIA_CONFORMANCE_ROLE", "server".to_string()),
        ("ACACIA_CONFORMANCE_TRANSPORT", transport.name().to_string()),
        ("ACACIA_CONFORMANCE_HTTP_PORT", http_port.to_string()),
        ("ACACIA_CONFORMANCE_NETWORK_PORT", network_port.to_string()),
        (
            "ACACIA_CONFORMANCE_INSTANCE_TOKEN",
            instance_token.to_string(),
        ),
    ]
}
