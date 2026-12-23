use std::{
    fs,
    io::Write,
    net::{Shutdown, SocketAddr, TcpStream},
    path::Path,
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use acacia_app::engine::PublishedValue;
use serde_json::Value;

use super::{
    display::Display,
    http::{http_request, metric_value, try_http_request, wait_for_status},
    process::ProcessGuard,
    support::Transport,
};

const CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_CLIENT ";
const RUNTIME_CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT ";
const PROCESS_TIMEOUT: Duration = Duration::from_secs(75);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const PORT_BIND_ATTEMPTS: usize = 8;

/// Where a server listens, in the text the engine published for it.
struct ServerAddresses {
    http: SocketAddr,
    /// The endpoint of the transport, in the form `net.listen` and `net.connect` take.
    network: String,
    /// The QUIC development certificate, in the form `net.quic.trust` takes. A WebSocket server
    /// has none.
    quic_trust: Option<String>,
}

impl ServerAddresses {
    /// The addresses in what the server printed so far, or `None` until it published them all.
    fn published(server: &ProcessGuard, transport: Transport) -> Option<Self> {
        let stdout = fs::read_to_string(&server.stdout_path).expect("read server stdout");
        let http = published_value(&stdout, "http.bound")?;
        let (network, quic_trust) = match transport {
            Transport::Quic => (
                published_value(&stdout, "net.bound.quic")?,
                Some(format!("pin:{}", published_value(&stdout, "net.quic.pin")?)),
            ),
            Transport::WebSocket => (published_value(&stdout, "net.bound.ws")?, None),
        };
        Some(Self {
            http: http
                .parse()
                .unwrap_or_else(|error| panic!("published HTTP address `{http}`: {error}")),
            network,
            quic_trust,
        })
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.http)
    }
}

/// The first value published for `key`. A last line without its ending is still being written.
fn published_value(stdout: &str, key: &str) -> Option<String> {
    stdout
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .filter_map(PublishedValue::parse_line)
        .find(|published| published.key.as_str() == key)
        .map(|published| published.value)
}

pub(super) fn run_transport_scenario(
    display: &Display,
    transport: Transport,
    client_executable: &Path,
    server_executable: &Path,
    staging_root: &Path,
    iterations: usize,
    soak_seconds: u64,
) -> [Value; 2] {
    let scenario_dir = staging_root.join(transport.name());
    fs::create_dir_all(&scenario_dir).expect("create scenario log directory");
    let server_working_dir = server_executable.parent().expect("server working directory");
    let client_working_dir = client_executable.parent().expect("client working directory");
    let (mut server, addresses) = spawn_server_with_retry(
        transport,
        server_executable,
        server_working_dir,
        &scenario_dir,
        "server",
        None,
    );
    let http_port = addresses.http.port();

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
        display,
        client_executable,
        client_working_dir,
        &scenario_dir,
        "client-1",
        &addresses,
        0xA11CE001,
        iterations,
        soak_seconds,
    );
    let second = spawn_client(
        display,
        client_executable,
        client_working_dir,
        &scenario_dir,
        "client-2",
        &addresses,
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
        display,
        client_executable,
        client_working_dir,
        &scenario_dir,
        &addresses,
        0xA11CE003,
    );
    assert_runtime_client_state(http_port);

    assert_request_cancellation(http_port);
    assert_world_backpressure(http_port);
    assert_metrics_settle(http_port);
    assert_http_restart(http_port);
    assert_port_conflict(
        transport,
        addresses.http,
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

    let (mut relaunched, relaunched_addresses) = spawn_server_with_retry(
        transport,
        server_executable,
        server_working_dir,
        &scenario_dir,
        "server-relaunch",
        Some(&addresses),
    );
    assert_eq!(relaunched_addresses.http, addresses.http);
    assert_eq!(relaunched_addresses.network, addresses.network);
    let status = relaunched.terminate(Duration::from_secs(10));
    assert!(
        status.success(),
        "relaunched server did not stop cleanly: {status}\n{}",
        relaunched.logs()
    );
    [first_result, second_result]
}

fn assert_runtime_client_state(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last_state = Value::Null;
    while Instant::now() < deadline {
        let response = http_request(port, "GET", "/state", b"");
        assert_eq!(response.status, 200, "state route failed: {}", response.text());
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
    display: &Display,
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    log_name: &str,
    server: &ServerAddresses,
    nonce: u64,
    iterations: usize,
    soak_seconds: u64,
) -> ProcessGuard {
    display.spawn(
        executable,
        working_dir,
        log_dir,
        log_name,
        &[
            ("ACACIA_CONFORMANCE_ROLE", "client".to_string()),
            ("ACACIA_NET_CONNECT", server.network.clone()),
            ("ACACIA_CONFORMANCE_HTTP_BASE", server.base_url()),
            ("ACACIA_CONFORMANCE_CLIENT_NONCE", nonce.to_string()),
            ("ACACIA_CONFORMANCE_ITERATIONS", iterations.to_string()),
            ("ACACIA_CONFORMANCE_SOAK_SECONDS", soak_seconds.to_string()),
            (
                "ACACIA_CONFORMANCE_MEASURE",
                if soak_seconds > 0 { "1" } else { "0" }.into(),
            ),
            ("ACACIA_CONFORMANCE_RELEASE_FILE", String::new()),
        ],
    )
}

fn assert_runtime_client_facade(
    display: &Display,
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    server: &ServerAddresses,
    nonce: u64,
) {
    let mut variables = vec![
        ("ACACIA_CONFORMANCE_ROLE", "runtime-client".to_string()),
        ("ACACIA_NET_CONNECT", server.network.clone()),
        ("ACACIA_CONFORMANCE_HTTP_BASE", server.base_url()),
        ("ACACIA_CONFORMANCE_CLIENT_NONCE", nonce.to_string()),
    ];
    variables.extend(server.quic_trust.clone().map(|trust| ("ACACIA_NET_QUIC_TRUST", trust)));
    let mut client = display.spawn(executable, working_dir, log_dir, "runtime-client", &variables);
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
    client.assert_no_surface_errors();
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
        assert_eq!(result[field].as_bool(), Some(true), "runtime client result: {result}");
    }
}

fn wait_for_client(mut client: ProcessGuard, iterations: usize, soak_seconds: u64) -> Value {
    let timeout = PROCESS_TIMEOUT
        .checked_add(Duration::from_secs(soak_seconds))
        .unwrap_or(Duration::MAX)
        .min(Duration::from_secs(970));
    let status = client
        .wait_timeout(timeout)
        .unwrap_or_else(|| panic!("client {} timed out after {timeout:?}\n{}", client.pid(), client.logs()));
    assert!(status.success(), "client failed with {status}\n{}", client.logs());
    let stdout = fs::read_to_string(&client.stdout_path).expect("read client stdout");
    client.assert_no_surface_errors();
    let marker = stdout
        .lines()
        .find_map(|line| line.strip_prefix(CLIENT_RESULT_MARKER))
        .unwrap_or_else(|| panic!("client result marker missing\n{}", client.logs()));
    let result: Value =
        serde_json::from_str(marker).unwrap_or_else(|error| panic!("invalid client result ({error}): {marker}"));
    for field in [
        "Succeeded",
        "TypedHttp",
        "ServiceInjection",
        "WorldThread",
        "BroadcastReceived",
        "ReplayRejected",
    ] {
        assert_eq!(result[field].as_bool(), Some(true), "client result: {result}");
    }
    assert!(
        result["Pongs"].as_u64().unwrap_or(0) >= u64::try_from(iterations).expect("iterations fit u64"),
        "client result: {result}"
    );
    result
}

fn assert_request_cancellation(port: u16) {
    let before = http_request(port, "GET", "/cancel-state", b"").json();
    let started_before = before["WaitRequestsStarted"].as_u64().unwrap_or(0);
    let cancelled_before = before["CancelledRequests"].as_u64().unwrap_or(0);
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).expect("connect cancellation probe");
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
        if response.status == 200 && response.json()["CancelledRequests"].as_u64().unwrap_or(0) > cancelled_before {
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
    assert_eq!(response.status, 202, "restart request failed: {}", response.text());

    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut saw_new_generation = false;
    while Instant::now() < deadline {
        if let Some(state) = try_http_request(port, "GET", "/state", b"")
            && state.status == 200
        {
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
    occupied_http: SocketAddr,
    server_executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
) {
    let log_name = "server-port-conflict";
    let mut conflict = ProcessGuard::spawn(
        server_executable,
        working_dir,
        log_dir,
        log_name,
        &server_variables(
            occupied_http,
            any_free_port(transport),
            &instance_token(transport, log_name, 1),
        ),
    );
    let status = conflict
        .wait_timeout(STARTUP_TIMEOUT)
        .unwrap_or_else(|| panic!("server with occupied HTTP port did not exit\n{}", conflict.logs()));
    assert!(
        !status.success(),
        "server with occupied HTTP port unexpectedly succeeded\n{}",
        conflict.logs()
    );
    let logs = conflict.logs();
    let normalized_logs = logs.to_ascii_lowercase();
    assert!(
        normalized_logs.contains("address already in use") && normalized_logs.contains("acacia_http_server_start"),
        "server failed for an unexpected reason instead of the occupied required HTTP bind\n{logs}"
    );
    assert!(
        !logs.contains("Aborted (core dumped)") && !logs.contains("SIGABRT"),
        "port conflict escaped containment\n{logs}"
    );
}

/// The loopback endpoint that lets the server bind any free port of the transport.
fn any_free_port(transport: Transport) -> &'static str {
    match transport {
        Transport::Quic => "quic://127.0.0.1:0",
        Transport::WebSocket => "ws://127.0.0.1:0/acacia",
    }
}

fn spawn_server_with_retry(
    transport: Transport,
    server_executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    log_prefix: &str,
    fixed: Option<&ServerAddresses>,
) -> (ProcessGuard, ServerAddresses) {
    let (http, network) = fixed.map_or_else(
        || (SocketAddr::from(([127, 0, 0, 1], 0)), any_free_port(transport)),
        |addresses| (addresses.http, addresses.network.as_str()),
    );
    let mut last_failure = String::new();
    for attempt in 1..=PORT_BIND_ATTEMPTS {
        let log_name = format!("{log_prefix}-{attempt}");
        let instance_token = instance_token(transport, log_prefix, attempt);
        let mut server = ProcessGuard::spawn(
            server_executable,
            working_dir,
            log_dir,
            &log_name,
            &server_variables(http, network, &instance_token),
        );
        match wait_for_running_server(&mut server, transport, &instance_token, STARTUP_TIMEOUT) {
            Ok(addresses) => return (server, addresses),
            Err(failure) => {
                let bind_collision = failure.to_ascii_lowercase().contains("address already in use");
                last_failure = failure;
                if !bind_collision {
                    panic!("server startup failed:\n{last_failure}");
                }
            }
        }
    }
    panic!("server could not bind its HTTP and network ports after {PORT_BIND_ATTEMPTS} attempts:\n{last_failure}")
}

fn wait_for_running_server(
    server: &mut ProcessGuard,
    transport: Transport,
    instance_token: &str,
    timeout: Duration,
) -> Result<ServerAddresses, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(status) = server.try_wait() {
            return Err(format!("server exited during startup with {status}\n{}", server.logs()));
        }
        if let Some(addresses) = ServerAddresses::published(server, transport) {
            let http_port = addresses.http.port();
            let owns_state = try_http_request(http_port, "GET", "/state", b"")
                .filter(|response| response.status == 200)
                .and_then(|response| serde_json::from_slice::<Value>(&response.body).ok())
                .and_then(|state| state["InstanceToken"].as_str().map(str::to_owned))
                .is_some_and(|token| token == instance_token);
            let live =
                try_http_request(http_port, "GET", "/health/live", b"").is_some_and(|response| response.status == 200);
            if owns_state && live && server.try_wait().is_none() {
                return Ok(addresses);
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    Err(format!(
        "server did not publish its addresses and expose /state within {timeout:?}\n{}",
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

fn server_variables(http: SocketAddr, network: &str, instance_token: &str) -> [(&'static str, String); 5] {
    [
        ("ACACIA_CONFORMANCE_ROLE", "server".to_string()),
        ("ACACIA_NET_LISTEN", network.to_string()),
        ("ACACIA_NET_QUIC_IDENTITY", "dev".to_string()),
        ("ACACIA_HTTP_LISTEN", http.to_string()),
        ("ACACIA_CONFORMANCE_INSTANCE_TOKEN", instance_token.to_string()),
    ]
}
