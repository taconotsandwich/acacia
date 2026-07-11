#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use wait_timeout::ChildExt;

const CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_CLIENT ";
const RUNTIME_CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT ";
const PROCESS_TIMEOUT: Duration = Duration::from_secs(75);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HTTP_RESPONSE_HEADER_BYTES: usize = 32 * 1024;
const MAX_HTTP_RESPONSE_BODY_BYTES: usize = 128 * 1024;
const PORT_BIND_ATTEMPTS: usize = 8;
const RUNTIME_BUILD_RECEIPT: &str = "runtime-build.toml";

#[derive(Clone, Copy, Debug)]
enum Transport {
    Quic,
    WebSocket,
}

impl Transport {
    fn name(self) -> &'static str {
        match self {
            Self::Quic => "quic",
            Self::WebSocket => "websocket",
        }
    }
}

#[derive(Debug)]
struct HttpResponse {
    status: u16,
    body: Vec<u8>,
}

struct CargoLockSnapshot {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl CargoLockSnapshot {
    fn capture(workspace: &Path) -> Self {
        let path = workspace.join("Cargo.lock");
        let bytes =
            fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        Self { path, bytes }
    }

    fn assert_unchanged(&self) {
        let current = fs::read(&self.path)
            .unwrap_or_else(|error| panic!("read {}: {error}", self.path.display()));
        assert!(
            current == self.bytes,
            "backend conformance changed {}",
            self.path.display()
        );
    }
}

#[derive(Debug)]
struct RuntimeBuildInput {
    default_features: bool,
    cargo_features: Option<String>,
}

impl HttpResponse {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("invalid JSON response ({error}): {}", self.text()))
    }
}

struct ProcessGuard {
    child: Child,
    stdout_path: PathBuf,
    stderr_path: PathBuf,
}

impl ProcessGuard {
    fn spawn(
        executable: &Path,
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> Self {
        let command = Command::new(executable);
        Self::spawn_command(
            command,
            executable,
            working_dir,
            log_dir,
            log_name,
            variables,
        )
    }

    fn spawn_with_virtual_display(
        executable: &Path,
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> Self {
        let mut command = Command::new("xvfb-run");
        command
            .arg("-a")
            .arg("--server-args=-screen 0 1280x720x24 -nolisten tcp")
            .arg(executable);
        Self::spawn_command(
            command,
            executable,
            working_dir,
            log_dir,
            log_name,
            variables,
        )
    }

    fn spawn_command(
        mut command: Command,
        executable: &Path,
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> Self {
        let stdout_path = log_dir.join(format!("{log_name}.stdout.log"));
        let stderr_path = log_dir.join(format!("{log_name}.stderr.log"));
        let stdout = File::create(&stdout_path)
            .unwrap_or_else(|error| panic!("create {}: {error}", stdout_path.display()));
        let stderr = File::create(&stderr_path)
            .unwrap_or_else(|error| panic!("create {}: {error}", stderr_path.display()));
        command
            .current_dir(working_dir)
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        for (key, value) in variables {
            command.env(key, value);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command
            .spawn()
            .unwrap_or_else(|error| panic!("launch {}: {error}", executable.display()));
        Self {
            child,
            stdout_path,
            stderr_path,
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn wait_timeout(&mut self, timeout: Duration) -> Option<ExitStatus> {
        self.child
            .wait_timeout(timeout)
            .unwrap_or_else(|error| panic!("wait for process {}: {error}", self.pid()))
    }

    fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child
            .try_wait()
            .unwrap_or_else(|error| panic!("query process {}: {error}", self.pid()))
    }

    fn logs(&self) -> String {
        format!(
            "stdout:\n{}\nstderr:\n{}",
            fs::read_to_string(&self.stdout_path).unwrap_or_default(),
            fs::read_to_string(&self.stderr_path).unwrap_or_default()
        )
    }

    fn terminate(&mut self, timeout: Duration) -> ExitStatus {
        if let Some(status) = self
            .child
            .try_wait()
            .unwrap_or_else(|error| panic!("query process {}: {error}", self.pid()))
        {
            let _ = self.kill_group();
            return status;
        }

        if !self.terminate_group() {
            if let Some(status) = self
                .child
                .try_wait()
                .unwrap_or_else(|error| panic!("query process {}: {error}", self.pid()))
            {
                let _ = self.kill_group();
                return status;
            }
            panic!("failed to SIGTERM process {}", self.pid());
        }
        if let Some(status) = self.wait_timeout(timeout) {
            let _ = self.kill_group();
            return status;
        }

        let _ = self.kill_group();
        let _ = self.child.kill();
        let _ = self.child.wait();
        panic!(
            "process {} did not exit after SIGTERM\n{}",
            self.pid(),
            self.logs()
        );
    }

    fn terminate_group(&mut self) -> bool {
        #[cfg(unix)]
        {
            return self.signal_group(libc::SIGTERM);
        }
        #[cfg(not(unix))]
        {
            self.child.kill().is_ok()
        }
    }

    fn kill_group(&mut self) -> bool {
        #[cfg(unix)]
        {
            return self.signal_group(libc::SIGKILL);
        }
        #[cfg(not(unix))]
        {
            self.child.kill().is_ok()
        }
    }

    #[cfg(unix)]
    fn signal_group(&mut self, signal: i32) -> bool {
        let process_group = -(self.pid() as i32);
        // SAFETY: the child is the leader of the fresh process group set at spawn.
        let status = unsafe { libc::kill(process_group, signal) };
        status == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if thread::panicking() {
            eprintln!(
                "process {} logs during test failure:\n{}",
                self.pid(),
                self.logs()
            );
        }
        let running = self.child.try_wait().ok().flatten().is_none();
        let _ = self.kill_group();
        if running {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
#[ignore = "builds and launches real Linux client and dedicated-server products"]
fn backend_conformance() {
    require_virtual_display_wrapper();
    let workspace = workspace_root();
    let staged = tempfile::Builder::new()
        .prefix("acacia-backend-conformance-")
        .tempdir()
        .expect("create backend conformance staging directory");
    let project = staged.path().join("project");
    copy_dir_recursive(&fixture_root(), &project);

    let cargo_lock = CargoLockSnapshot::capture(&workspace);
    build_cli(&workspace, &cargo_lock);
    build_product(&workspace, &project, false, &cargo_lock);
    build_product(&workspace, &project, true, &cargo_lock);

    let client_build = project.join("build/x86_64-unknown-linux-gnu/dev");
    let server_build = client_build.join("server");
    let client = client_build.join("linked/backend-conformance");
    let server = server_build.join("linked/backend-conformanceServer");
    assert!(
        client.is_file(),
        "missing client product {}",
        client.display()
    );
    assert!(
        server.is_file(),
        "missing server product {}",
        server.display()
    );
    assert_ne!(
        fs::canonicalize(&client).expect("canonical client product"),
        fs::canonicalize(&server).expect("canonical server product")
    );
    assert_dependency_slices(&workspace, &client_build, &server_build, &cargo_lock);
    cargo_lock.assert_unchanged();

    let soak_seconds = env::var("ACACIA_CONFORMANCE_SOAK_SECONDS")
        .ok()
        .map(|value| {
            value
                .parse::<u64>()
                .unwrap_or_else(|error| panic!("invalid soak duration {value:?}: {error}"))
        })
        .unwrap_or(0);
    assert!(
        soak_seconds <= 900,
        "soak duration is bounded to 900 seconds"
    );
    let iterations = 16;
    let quic_soak_seconds = soak_seconds / 2;
    let websocket_soak_seconds = soak_seconds - quic_soak_seconds;

    run_transport_scenario(
        Transport::Quic,
        &client,
        &server,
        staged.path(),
        iterations,
        quic_soak_seconds,
    );
    run_transport_scenario(
        Transport::WebSocket,
        &client,
        &server,
        staged.path(),
        iterations,
        websocket_soak_seconds,
    );
    cargo_lock.assert_unchanged();
}

fn require_virtual_display_wrapper() {
    let status = Command::new("xvfb-run")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("backend conformance requires xvfb-run");
    assert!(status.success(), "xvfb-run preflight failed: {status}");
}

fn run_transport_scenario(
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

fn wait_for_status(port: u16, path: &str, expected: u16, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut last = None;
    while Instant::now() < deadline {
        if let Some(response) = try_http_request(port, "GET", path, b"") {
            let status = response.status;
            last = Some(response);
            if status == expected {
                return;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "{path} did not reach HTTP {expected}; last response: {:?}",
        last.map(|response| (response.status, response.text()))
    );
}

fn try_http_request(port: u16, method: &str, path: &str, body: &[u8]) -> Option<HttpResponse> {
    http_request_result(port, method, path, body).ok()
}

fn http_request(port: u16, method: &str, path: &str, body: &[u8]) -> HttpResponse {
    http_request_result(port, method, path, body)
        .unwrap_or_else(|error| panic!("HTTP {method} {path} failed: {error}"))
}

fn http_request_result(
    port: u16,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<HttpResponse, String> {
    let deadline = Instant::now()
        .checked_add(HTTP_REQUEST_TIMEOUT)
        .ok_or_else(|| "HTTP request deadline overflowed".to_string())?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream =
        TcpStream::connect_timeout(&address, remaining_http_time(deadline, "connect")?)
            .map_err(|error| format!("connect http://{address}{path}: {error}"))?;
    let headers = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    write_http_bytes(&mut stream, headers.as_bytes(), deadline, "request headers")?;
    write_http_bytes(&mut stream, body, deadline, "request body")?;
    read_http_response(&mut stream, deadline)
}

fn remaining_http_time(deadline: Instant, operation: &str) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| format!("HTTP {operation} exceeded {HTTP_REQUEST_TIMEOUT:?}"))
}

fn write_http_bytes(
    stream: &mut TcpStream,
    mut bytes: &[u8],
    deadline: Instant,
    operation: &str,
) -> Result<(), String> {
    while !bytes.is_empty() {
        stream
            .set_write_timeout(Some(remaining_http_time(deadline, operation)?))
            .map_err(|error| format!("set HTTP write timeout: {error}"))?;
        let written = stream
            .write(bytes)
            .map_err(|error| format!("write HTTP {operation}: {error}"))?;
        if written == 0 {
            return Err(format!("write HTTP {operation}: connection closed"));
        }
        bytes = &bytes[written..];
    }
    Ok(())
}

fn read_http_response(stream: &mut TcpStream, deadline: Instant) -> Result<HttpResponse, String> {
    let mut bytes = Vec::with_capacity(4 * 1024);
    let mut buffer = [0_u8; 8 * 1024];
    let header_end = loop {
        if let Some(split) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break split + 4;
        }
        if bytes.len() > MAX_HTTP_RESPONSE_HEADER_BYTES {
            return Err(format!(
                "HTTP response headers exceed {MAX_HTTP_RESPONSE_HEADER_BYTES} bytes"
            ));
        }
        let read = read_http_bytes(stream, &mut buffer, deadline)?;
        if read == 0 {
            return Err("HTTP response ended before its headers completed".to_string());
        }
        bytes.extend_from_slice(&buffer[..read]);
    };
    if header_end - 4 > MAX_HTTP_RESPONSE_HEADER_BYTES {
        return Err(format!(
            "HTTP response headers exceed {MAX_HTTP_RESPONSE_HEADER_BYTES} bytes"
        ));
    }

    let (status, content_length) = parse_http_response_head(&bytes[..header_end - 4])?;
    if content_length > MAX_HTTP_RESPONSE_BODY_BYTES {
        return Err(format!(
            "HTTP response body length {content_length} exceeds {MAX_HTTP_RESPONSE_BODY_BYTES} bytes"
        ));
    }
    let response_end = header_end
        .checked_add(content_length)
        .ok_or_else(|| "HTTP response length overflowed".to_string())?;
    if bytes.len() > response_end {
        return Err("HTTP response contained bytes beyond its Content-Length".to_string());
    }
    while bytes.len() < response_end {
        let remaining = response_end - bytes.len();
        let chunk_len = remaining.min(buffer.len());
        let read = read_http_bytes(stream, &mut buffer[..chunk_len], deadline)?;
        if read == 0 {
            return Err(format!(
                "HTTP response ended after {} of {content_length} body bytes",
                bytes.len() - header_end
            ));
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    Ok(HttpResponse {
        status,
        body: bytes[header_end..response_end].to_vec(),
    })
}

fn read_http_bytes(
    stream: &mut TcpStream,
    buffer: &mut [u8],
    deadline: Instant,
) -> Result<usize, String> {
    stream
        .set_read_timeout(Some(remaining_http_time(deadline, "response read")?))
        .map_err(|error| format!("set HTTP read timeout: {error}"))?;
    stream
        .read(buffer)
        .map_err(|error| format!("read HTTP response: {error}"))
}

fn parse_http_response_head(headers: &[u8]) -> Result<(u16, usize), String> {
    let headers = std::str::from_utf8(headers)
        .map_err(|error| format!("HTTP response headers are not UTF-8: {error}"))?;
    let mut lines = headers.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "HTTP response status line is missing".to_string())?;
    let mut status_fields = status_line.split_ascii_whitespace();
    let protocol = status_fields
        .next()
        .ok_or_else(|| format!("malformed HTTP status: {status_line}"))?;
    if protocol != "HTTP/1.1" {
        return Err(format!("unsupported HTTP response protocol: {protocol}"));
    }
    let status = status_fields
        .next()
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| format!("malformed HTTP status: {status_line}"))?;

    let mut content_length = None;
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("malformed HTTP response header: {line}"))?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err("chunked HTTP responses are not accepted by this harness".to_string());
        }
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err("HTTP response contains duplicate Content-Length headers".to_string());
            }
            content_length = Some(
                value
                    .parse::<usize>()
                    .map_err(|error| format!("invalid HTTP Content-Length {value:?}: {error}"))?,
            );
        }
    }
    let content_length = content_length
        .ok_or_else(|| "HTTP response is missing Content-Length framing".to_string())?;
    Ok((status, content_length))
}

fn metric_value(metrics: &str, name: &str) -> u64 {
    metrics
        .lines()
        .find_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            (fields.next() == Some(name))
                .then(|| fields.next()?.parse::<u64>().ok())
                .flatten()
        })
        .unwrap_or_else(|| panic!("metric {name:?} missing from:\n{metrics}"))
}

fn build_cli(workspace: &Path, cargo_lock: &CargoLockSnapshot) {
    let status = Command::new("cargo")
        .current_dir(workspace)
        .args([
            "build",
            "--locked",
            "-p",
            "acacia-cli",
            "--features",
            "build",
        ])
        .status()
        .expect("build Acacia CLI");
    cargo_lock.assert_unchanged();
    assert!(status.success(), "Acacia CLI build failed: {status}");
}

fn build_product(workspace: &Path, project: &Path, server: bool, cargo_lock: &CargoLockSnapshot) {
    let cli = cargo_target_dir(workspace).join("debug/acacia");
    let mut command = Command::new(&cli);
    command
        .current_dir(workspace)
        .arg("build")
        .arg("--project")
        .arg(project)
        .args(["--target", "linux"]);
    if server {
        command.arg("--server");
    }
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("run {}: {error}", cli.display()));
    cargo_lock.assert_unchanged();
    assert!(
        status.success(),
        "{} product build failed: {status}",
        if server { "server" } else { "client" }
    );
}

fn assert_dependency_slices(
    workspace: &Path,
    client_build: &Path,
    server_build: &Path,
    cargo_lock: &CargoLockSnapshot,
) {
    let client_input = runtime_build_input(client_build);
    let server_input = runtime_build_input(server_build);
    assert!(
        !runtime_feature_enabled(&client_input, "server"),
        "client runtime build receipt enabled the server feature: {client_input:?}"
    );
    assert!(
        runtime_feature_enabled(&server_input, "server"),
        "server runtime build receipt lacks the server feature: {server_input:?}"
    );

    let client = cargo_tree(workspace, &client_input, cargo_lock);
    assert!(
        !tree_has_package(&client, "hyper"),
        "client tree contains Hyper"
    );
    for package in ["winit", "wgpu", "acacia-render", "acacia-window"] {
        assert!(
            tree_has_package(&client, package),
            "client tree lacks presentation package {package}"
        );
    }

    let server = cargo_tree(workspace, &server_input, cargo_lock);
    assert!(
        tree_has_package(&server, "hyper"),
        "server tree lacks Hyper"
    );
    for package in ["winit", "wgpu", "acacia-render", "acacia-window"] {
        assert!(
            !tree_has_package(&server, package),
            "server tree contains presentation package {package}"
        );
    }
}

fn runtime_build_input(build_dir: &Path) -> RuntimeBuildInput {
    let path = build_dir.join(RUNTIME_BUILD_RECEIPT);
    let encoded = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let receipt = encoded
        .parse::<toml::Value>()
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    let table = receipt
        .as_table()
        .unwrap_or_else(|| panic!("{} must contain a TOML table", path.display()));
    assert_eq!(
        table.get("version").and_then(toml::Value::as_integer),
        Some(1),
        "unsupported runtime build receipt {}",
        path.display()
    );
    assert_eq!(
        table.get("package").and_then(toml::Value::as_str),
        Some("acacia-runtime"),
        "unexpected runtime package in {}",
        path.display()
    );
    assert_eq!(
        table.get("subcommand").and_then(toml::Value::as_str),
        Some("build"),
        "Linux product runtime must be built by cargo build in {}",
        path.display()
    );
    assert_eq!(
        table.get("locked").and_then(toml::Value::as_bool),
        Some(true),
        "runtime build was not locked in {}",
        path.display()
    );
    let default_features = table
        .get("default_features")
        .and_then(toml::Value::as_bool)
        .unwrap_or_else(|| panic!("default_features is missing from {}", path.display()));
    let cargo_features = table.get("cargo_features").map(|value| {
        let features = value
            .as_str()
            .unwrap_or_else(|| panic!("cargo_features must be a string in {}", path.display()));
        assert!(
            !features.is_empty(),
            "cargo_features cannot be empty in {}",
            path.display()
        );
        features.to_string()
    });
    RuntimeBuildInput {
        default_features,
        cargo_features,
    }
}

fn runtime_feature_enabled(input: &RuntimeBuildInput, expected: &str) -> bool {
    input
        .cargo_features
        .as_deref()
        .is_some_and(|features| features.split(',').any(|feature| feature == expected))
}

fn cargo_tree(
    workspace: &Path,
    input: &RuntimeBuildInput,
    cargo_lock: &CargoLockSnapshot,
) -> String {
    let mut command = Command::new("cargo");
    command.current_dir(workspace).args([
        "tree",
        "--locked",
        "-p",
        "acacia-runtime",
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ]);
    if !input.default_features {
        command.arg("--no-default-features");
    }
    if let Some(features) = input.cargo_features.as_deref() {
        command.arg("--features").arg(features);
    }
    let output = command.output().expect("inspect runtime dependency tree");
    cargo_lock.assert_unchanged();
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree output is UTF-8")
}

fn tree_has_package(tree: &str, package: &str) -> bool {
    tree.lines().any(|line| {
        line.strip_prefix(package)
            .is_some_and(|suffix| suffix.starts_with(' ') || suffix.starts_with(" v"))
    })
}

fn cargo_target_dir(workspace: &Path) -> PathBuf {
    match env::var_os("CARGO_TARGET_DIR") {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                workspace.join(path)
            }
        }
        None => workspace.join("target"),
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical workspace root")
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/backend-conformance")
}

fn copy_dir_recursive(source: &Path, destination: &Path) {
    fs::create_dir_all(destination)
        .unwrap_or_else(|error| panic!("create {}: {error}", destination.display()));
    for entry in
        fs::read_dir(source).unwrap_or_else(|error| panic!("read {}: {error}", source.display()))
    {
        let entry = entry.expect("read fixture entry");
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if entry.file_type().expect("read fixture entry type").is_dir() {
            copy_dir_recursive(&source_path, &destination_path);
        } else {
            fs::copy(&source_path, &destination_path).unwrap_or_else(|error| {
                panic!(
                    "copy {} to {}: {error}",
                    source_path.display(),
                    destination_path.display()
                )
            });
        }
    }
}

fn free_service_ports(transport: Transport) -> (u16, u16) {
    for _ in 0..32 {
        let http = TcpListener::bind(("127.0.0.1", 0)).expect("reserve ephemeral HTTP port");
        let http_port = http.local_addr().expect("read HTTP port").port();
        let network_port = match transport {
            Transport::Quic => UdpSocket::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral QUIC port")
                .local_addr()
                .expect("read QUIC port")
                .port(),
            Transport::WebSocket => TcpListener::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral WebSocket port")
                .local_addr()
                .expect("read WebSocket port")
                .port(),
        };
        if network_port != http_port {
            return (http_port, network_port);
        }
    }
    panic!("failed to reserve distinct HTTP and network ports");
}

fn free_network_port_except(transport: Transport, excluded: u16) -> u16 {
    for _ in 0..32 {
        let port = match transport {
            Transport::Quic => UdpSocket::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral QUIC port")
                .local_addr()
                .expect("read QUIC port")
                .port(),
            Transport::WebSocket => TcpListener::bind(("127.0.0.1", 0))
                .expect("reserve ephemeral WebSocket port")
                .local_addr()
                .expect("read WebSocket port")
                .port(),
        };
        if port != excluded {
            return port;
        }
    }
    panic!("failed to reserve a network port distinct from {excluded}");
}
