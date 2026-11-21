use super::*;

pub(crate) fn state_u64(state: &Value, field: &str) -> u64 {
    state[field]
        .as_u64()
        .unwrap_or_else(|| panic!("state field {field:?} is not an unsigned integer: {state}"))
}

pub(super) fn wait_for_state(
    server: &mut ProcessGuard,
    http_port: u16,
    timeout: Duration,
    target: &str,
    reached: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + timeout;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        if let Some(status) = server.try_wait() {
            panic!("server exited with {status}\n{}", server.logs());
        }
        if let Some(response) = try_http_request(http_port, "GET", "/state", b"")
            && response.status == 200
        {
            last = response.json();
            if reached(&last) {
                return last;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "server did not reach {target} within {timeout:?}: {last}\n{}",
        server.logs()
    );
}

pub(crate) fn wait_for_connection_count(
    server: &mut ProcessGuard,
    http_port: u16,
    expected: usize,
    timeout: Duration,
) -> Value {
    let expected = u64::try_from(expected).expect("connection count fits u64");
    let reached = |state: &Value| {
        let active = state_u64(state, "ActiveConnections");
        let opened = state_u64(state, "ConnectionsOpened");
        let closed = state_u64(state, "ConnectionsClosed");
        opened >= closed && active == expected && opened - closed == expected
    };
    wait_for_state(
        server,
        http_port,
        timeout,
        &format!("{expected} live connections"),
        reached,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn assert_remote_server_shutdown(
    display: &Display,
    server: &mut ProcessGuard,
    client_executable: &Path,
    client_working_dir: &Path,
    log_dir: &Path,
    base_url: &str,
    network_port: u16,
    http_port: u16,
) {
    let state = http_request(http_port, "GET", "/state", b"").json();
    let ready_clients = state_u64(&state, "ReadyClients");
    let client = spawn_client(
        display,
        client_executable,
        client_working_dir,
        log_dir,
        "remote-shutdown-client",
        base_url,
        network_port,
        0xA11C_EFFF,
        SHUTDOWN_CLIENT_ITERATIONS,
        0,
        None,
        true,
        false,
        None,
    );
    wait_for_connection_count(server, http_port, 1, STATE_TIMEOUT);
    // Wait until the client has published its identity and ConformanceReady.
    // This probe then idles: sending while the server closes may legitimately
    // fail before the peer-close event reaches the managed client.
    let client_ready = |state: &Value| state_u64(state, "ReadyClients") > ready_clients;
    wait_for_state(
        server,
        http_port,
        STATE_TIMEOUT,
        "shutdown client readiness",
        client_ready,
    );
    let status = server.terminate(Duration::from_secs(10));
    assert!(
        status.success(),
        "server did not shut down cleanly: {status}\n{}",
        server.logs()
    );
    let result = wait_for_client(client, Duration::from_secs(20));
    assert_eq!(result["Succeeded"].as_bool(), Some(false), "{result}");
    let error = result["Error"]
        .as_str()
        .expect("remote shutdown client must report an error")
        .to_ascii_lowercase();
    assert!(
        error.contains("disconnected: closedbypeer"),
        "server shutdown did not produce a clean remote disconnect: {result}"
    );
}

pub(super) fn spawn_server(
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    http_port: u16,
    network_port: u16,
    instance_token: &str,
) -> ProcessGuard {
    let variables = [
        ("ACACIA_CONFORMANCE_ROLE", "server".to_string()),
        (
            "ACACIA_CONFORMANCE_TRANSPORT",
            Transport::Quic.name().to_string(),
        ),
        ("ACACIA_CONFORMANCE_HTTP_PORT", http_port.to_string()),
        ("ACACIA_CONFORMANCE_NETWORK_PORT", network_port.to_string()),
        (
            "ACACIA_CONFORMANCE_INSTANCE_TOKEN",
            instance_token.to_string(),
        ),
        ("ACACIA_CONFORMANCE_GAME_HOST", "127.0.0.1".to_string()),
        ("ACACIA_CONFORMANCE_HTTP_HOST", "127.0.0.1".to_string()),
    ];
    let mut server = ProcessGuard::spawn(executable, working_dir, log_dir, "server", &variables);
    wait_for_running_server(&mut server, http_port, instance_token, STARTUP_TIMEOUT);
    server
}

pub(super) fn wait_for_running_server(
    server: &mut ProcessGuard,
    http_port: u16,
    instance_token: &str,
    timeout: Duration,
) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(status) = server.try_wait() {
            panic!(
                "server exited during startup with {status}\n{}",
                server.logs()
            );
        }
        let owns_state = try_http_request(http_port, "GET", "/state", b"")
            .filter(|response| response.status == 200)
            .and_then(|response| serde_json::from_slice::<Value>(&response.body).ok())
            .and_then(|state| state["InstanceToken"].as_str().map(str::to_owned))
            .is_some_and(|token| token == instance_token);
        let live = try_http_request(http_port, "GET", "/health/live", b"")
            .is_some_and(|response| response.status == 200);
        if owns_state && live && server.try_wait().is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "server did not expose owned state within {timeout:?}\n{}",
        server.logs()
    );
}

pub(super) fn request_readiness(port: u16) {
    let response = http_request(port, "POST", "/control/ready", b"");
    assert_eq!(
        response.status,
        202,
        "readiness transition failed: {}",
        response.text()
    );
}

pub(super) fn instance_token(profile: &str) -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock precedes Unix epoch")
        .as_nanos();
    format!(
        "net-impairment-{profile}-{}-{timestamp}",
        std::process::id()
    )
}
