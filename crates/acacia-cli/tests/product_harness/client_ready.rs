use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{http::try_http_request, process::ProcessGuard};

/// Stdout line prefix printed by conformance clients once startup and HTTP checks finish.
pub(super) const CLIENT_READY_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_CLIENT_READY ";

/// Extracts an integer state counter from a conformance server `/state` payload.
pub(super) fn state_u64(state: &Value, field: &str) -> u64 {
    state
        .get(field)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("missing integer field {field} in server state: {state}"))
}

/// Polls `/state` until `reached` returns true, failing early if server or any client exits.
pub(super) fn wait_for_state(
    mut server: Option<&mut ProcessGuard>,
    clients: &mut [ProcessGuard],
    http_port: u16,
    timeout: Duration,
    target: &str,
    reached: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + timeout;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        if let Some(srv) = server.as_deref_mut()
            && let Some(status) = srv.try_wait()
        {
            panic!("server exited with {status} while waiting for {target}\n{}", srv.logs());
        }
        for client in clients.iter_mut() {
            if let Some(status) = client.try_wait() {
                panic!(
                    "client pid {} exited with {status} while waiting for {target}\n{}",
                    client.pid(),
                    client.logs()
                );
            }
        }
        if let Some(response) = try_http_request(http_port, "GET", "/state", b"")
            && response.status == 200
        {
            last = response.json();
            if reached(&last) {
                if let Some(srv) = server.as_deref_mut() {
                    assert!(
                        !srv.logs().contains("NoLoader"),
                        "the server packed an asset type its runtime has no loader for\n{}",
                        srv.logs()
                    );
                }
                return last;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    let server_logs = server.map_or_else(String::new, |srv| format!("\n{}", srv.logs()));
    panic!("server did not reach {target} within {timeout:?}: {last}{server_logs}");
}

/// Waits for `ActiveConnections` on `/state` to reach `expected`.
pub(super) fn wait_for_connection_count(
    server: Option<&mut ProcessGuard>,
    clients: &mut [ProcessGuard],
    http_port: u16,
    expected: usize,
    timeout: Duration,
) -> Value {
    let expected_u64 = u64::try_from(expected).expect("connection count fits u64");
    let reached = |state: &Value| {
        let active = state_u64(state, "ActiveConnections");
        let opened = state_u64(state, "ConnectionsOpened");
        let closed = state_u64(state, "ConnectionsClosed");
        opened >= closed && active == expected_u64 && opened - closed == expected_u64
    };
    wait_for_state(
        server,
        clients,
        http_port,
        timeout,
        &format!("{expected} live connections"),
        reached,
    )
}

/// Waits for every client to emit `marker` on stdout, then writes `gate_path` to release connects.
pub(super) fn wait_for_clients_ready_and_release(
    clients: &mut [ProcessGuard],
    mut server: Option<&mut ProcessGuard>,
    marker: &str,
    gate_path: &Path,
    timeout: Duration,
) {
    assert!(
        !gate_path.exists(),
        "connect gate file already exists before client readiness: {}",
        gate_path.display()
    );
    let mut ready = vec![false; clients.len()];
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(srv) = server.as_deref_mut()
            && let Some(status) = srv.try_wait()
        {
            panic!(
                "server exited with {status} before clients became ready\n{}",
                srv.logs()
            );
        }
        for (index, client) in clients.iter_mut().enumerate() {
            if ready[index] {
                continue;
            }
            if stdout_has_marker(&client.stdout_path, marker) {
                ready[index] = true;
                continue;
            }
            if let Some(status) = client.try_wait() {
                panic!(
                    "client pid {} exited with {status} before printing ready marker\n{}",
                    client.pid(),
                    client.logs()
                );
            }
        }
        if ready.iter().all(|is_ready| *is_ready) {
            fs::write(gate_path, b"release").expect("write client connect gate file");
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }

    let mut details = String::new();
    for (index, client) in clients.iter().enumerate() {
        if !ready[index] {
            details.push_str(&format!(
                "\n--- unready client index {index} pid {} ---\n{}",
                client.pid(),
                client.logs()
            ));
        }
    }
    let server_logs = server.map_or_else(String::new, |srv| format!("\n--- server ---\n{}", srv.logs()));
    panic!("clients did not signal ready within {timeout:?}{details}{server_logs}");
}

fn stdout_has_marker(stdout_path: &Path, marker: &str) -> bool {
    fs::read_to_string(stdout_path).is_ok_and(|content| content.lines().any(|line| line.starts_with(marker)))
}
