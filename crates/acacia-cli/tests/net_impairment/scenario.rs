use std::{
    collections::HashSet,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

use super::{
    client_ready::{CLIENT_READY_MARKER, wait_for_clients_ready_and_release},
    display::Display,
    http::{http_request, try_http_request, wait_for_status},
    netns::NetemGuard,
    partition,
    process::ProcessGuard,
    profile::{Behavior, Profile},
    support::Transport,
};

#[path = "scenario/control.rs"]
mod control;
pub(super) use super::client_ready::{state_u64, wait_for_connection_count};
use control::{assert_remote_server_shutdown, instance_token, request_readiness, spawn_server};

const CLIENT_RESULT_MARKER: &str = "ACACIA_BACKEND_CONFORMANCE_CLIENT ";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const CLIENT_TIMEOUT: Duration = Duration::from_secs(90);
const STATE_TIMEOUT: Duration = Duration::from_secs(15);
const PARTITION_DURATION: Duration = Duration::from_secs(3);
const PARTITION_CLIENT_PONG_TIMEOUT: Duration = Duration::from_secs(10);
const SHUTDOWN_CLIENT_ITERATIONS: usize = 36_000;

#[derive(Clone, Copy, Debug)]
pub(super) struct ProfileMeasurement {
    pub(super) min_elapsed_ms: u64,
    pub(super) max_elapsed_ms: u64,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_profile(
    profile: &Profile,
    client_executable: &Path,
    server_executable: &Path,
    staging_root: &Path,
    http_port: u16,
    network_port: u16,
    qdisc: &NetemGuard,
    timed: bool,
) -> ProfileMeasurement {
    let scenario_dir = staging_root.join(profile.name);
    fs::create_dir_all(&scenario_dir).expect("create net impairment scenario directory");
    let release_file =
        (!timed && profile.behavior == Behavior::Partition).then(|| scenario_dir.join("release-clients"));
    let display = Display::start(&scenario_dir);
    let server_working_dir = server_executable.parent().expect("server working directory");
    let client_working_dir = client_executable.parent().expect("client working directory");
    let instance_token = instance_token(profile.name);
    let mut server = spawn_server(
        server_executable,
        server_working_dir,
        &scenario_dir,
        http_port,
        network_port,
        &instance_token,
    );

    let initial_ready = http_request(http_port, "GET", "/health/ready", b"");
    assert_eq!(
        initial_ready.status,
        503,
        "readiness changed without /control/ready\n{}",
        server.logs()
    );
    request_readiness(http_port);
    wait_for_status(http_port, "/health/ready", 200, STARTUP_TIMEOUT);

    let base_url = format!("http://127.0.0.1:{http_port}");
    let connect_gate = scenario_dir.join("connect-gate-primary");
    let _ = fs::remove_file(&connect_gate);
    let mut clients = spawn_clients(
        &display,
        profile,
        client_executable,
        client_working_dir,
        &scenario_dir,
        &base_url,
        network_port,
        timed,
        release_file.as_deref(),
        Some(&connect_gate),
    );
    wait_for_clients_ready_and_release(
        &mut clients,
        Some(&mut server),
        CLIENT_READY_MARKER,
        &connect_gate,
        CLIENT_TIMEOUT,
    );
    if profile.behavior == Behavior::Partition {
        partition::run(
            profile,
            &mut server,
            &mut clients,
            http_port,
            qdisc,
            if timed { PARTITION_DURATION } else { Duration::ZERO },
            STATE_TIMEOUT,
        );
    } else {
        wait_for_connection_count(
            Some(&mut server),
            &mut clients,
            http_port,
            profile.client_count,
            STATE_TIMEOUT,
        );
    }

    if let Some(path) = &release_file {
        fs::write(path, b"partition delivery and recovery observed").expect("release partition correctness clients");
    }
    let client_timeout = CLIENT_TIMEOUT
        .checked_add(Duration::from_secs(profile.soak_seconds))
        .expect("client timeout overflow");
    let client_deadline = Instant::now() + client_timeout;
    let outcomes: Vec<Value> = clients
        .into_iter()
        .map(|client| wait_for_client_until(client, client_deadline))
        .collect();
    assert_client_outcomes(profile, &outcomes);
    let settled = wait_for_connection_count(Some(&mut server), &mut [], http_port, 0, STATE_TIMEOUT);
    assert_server_state(profile, &outcomes, &settled);

    let measurement = if timed {
        measurement(&outcomes)
    } else {
        ProfileMeasurement {
            min_elapsed_ms: 0,
            max_elapsed_ms: 0,
        }
    };

    if let Some(client_count) = profile.live_client_probe {
        assert_higher_client_count(
            &display,
            &mut server,
            client_executable,
            client_working_dir,
            &scenario_dir,
            &base_url,
            network_port,
            http_port,
            client_count,
        );
    }

    assert_remote_server_shutdown(
        &display,
        &mut server,
        client_executable,
        client_working_dir,
        &scenario_dir,
        &base_url,
        network_port,
        http_port,
    );
    measurement
}

#[allow(clippy::too_many_arguments)]
fn spawn_clients(
    display: &Display,
    profile: &Profile,
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    base_url: &str,
    network_port: u16,
    timed: bool,
    release_file: Option<&Path>,
    connect_gate: Option<&Path>,
) -> Vec<ProcessGuard> {
    let pong_timeout = (profile.behavior == Behavior::Partition).then_some(PARTITION_CLIENT_PONG_TIMEOUT);
    (0..profile.client_count)
        .map(|index| {
            spawn_client(
                display,
                executable,
                working_dir,
                log_dir,
                &format!("client-{}", index + 1),
                base_url,
                network_port,
                0xA11C_E000_u64 + u64::try_from(index).expect("client index fits u64") + 1,
                profile.iterations,
                profile.soak_seconds,
                pong_timeout,
                false,
                timed,
                release_file,
                connect_gate,
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn spawn_client(
    display: &Display,
    executable: &Path,
    working_dir: &Path,
    log_dir: &Path,
    log_name: &str,
    base_url: &str,
    network_port: u16,
    nonce: u64,
    iterations: usize,
    soak_seconds: u64,
    pong_timeout: Option<Duration>,
    wait_for_server_close: bool,
    timed: bool,
    release_file: Option<&Path>,
    connect_gate: Option<&Path>,
) -> ProcessGuard {
    let mut variables = vec![
        ("ACACIA_CONFORMANCE_ROLE", "client".to_string()),
        ("ACACIA_CONFORMANCE_TRANSPORT", Transport::Quic.name().to_string()),
        ("ACACIA_CONFORMANCE_HTTP_BASE", base_url.to_string()),
        ("ACACIA_CONFORMANCE_NETWORK_PORT", network_port.to_string()),
        ("ACACIA_CONFORMANCE_CLIENT_NONCE", nonce.to_string()),
        ("ACACIA_CONFORMANCE_ITERATIONS", iterations.to_string()),
        ("ACACIA_CONFORMANCE_SOAK_SECONDS", soak_seconds.to_string()),
        (
            "ACACIA_CONFORMANCE_WAIT_FOR_SERVER_CLOSE",
            if wait_for_server_close { "1" } else { "0" }.to_string(),
        ),
    ];
    variables.push(("ACACIA_CONFORMANCE_MEASURE", if timed { "1" } else { "0" }.into()));
    variables.push((
        "ACACIA_CONFORMANCE_RELEASE_FILE",
        release_file.map(|path| path.display().to_string()).unwrap_or_default(),
    ));
    variables.push((
        "ACACIA_CONFORMANCE_CONNECT_GATE_FILE",
        connect_gate.map(|path| path.display().to_string()).unwrap_or_default(),
    ));
    if let Some(timeout) = pong_timeout {
        variables.push((
            "ACACIA_CONFORMANCE_CLIENT_PONG_TIMEOUT_SECONDS",
            timeout.as_secs().to_string(),
        ));
    }
    display.spawn(executable, working_dir, log_dir, log_name, &variables)
}

fn wait_for_client(client: ProcessGuard, timeout: Duration) -> Value {
    wait_for_client_until(client, Instant::now() + timeout)
}

fn wait_for_client_until(mut client: ProcessGuard, deadline: Instant) -> Value {
    let timeout = deadline.saturating_duration_since(Instant::now());
    let status = client
        .wait_timeout(timeout)
        .unwrap_or_else(|| panic!("client {} timed out after {timeout:?}\n{}", client.pid(), client.logs()));
    let stdout = fs::read_to_string(&client.stdout_path).expect("read client stdout");
    client.assert_no_surface_errors();
    let markers: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix(CLIENT_RESULT_MARKER))
        .collect();
    assert_eq!(
        markers.len(),
        1,
        "client must print exactly one result marker\n{}",
        client.logs()
    );
    let result: Value = serde_json::from_str(markers[0])
        .unwrap_or_else(|error| panic!("invalid client result ({error}): {}", markers[0]));
    let succeeded = result["Succeeded"]
        .as_bool()
        .expect("client result Succeeded must be a boolean");
    assert_eq!(
        status.success(),
        succeeded,
        "client exit status and result disagree: {status}; {result}\n{}",
        client.logs()
    );
    result
}

#[allow(clippy::too_many_arguments)]
fn assert_higher_client_count(
    display: &Display,
    server: &mut ProcessGuard,
    client_executable: &Path,
    client_working_dir: &Path,
    log_dir: &Path,
    base_url: &str,
    network_port: u16,
    http_port: u16,
    client_count: usize,
) {
    let connect_gate = log_dir.join("connect-gate-higher-count");
    let _ = fs::remove_file(&connect_gate);
    let mut clients: Vec<ProcessGuard> = (0..client_count)
        .map(|index| {
            spawn_client(
                display,
                client_executable,
                client_working_dir,
                log_dir,
                &format!("higher-count-client-{}", index + 1),
                base_url,
                network_port,
                0xA11C_F000 + u64::try_from(index).expect("client index fits u64"),
                SHUTDOWN_CLIENT_ITERATIONS,
                0,
                None,
                false,
                false,
                None,
                Some(&connect_gate),
            )
        })
        .collect();
    wait_for_clients_ready_and_release(
        &mut clients,
        Some(server),
        CLIENT_READY_MARKER,
        &connect_gate,
        CLIENT_TIMEOUT,
    );
    wait_for_connection_count(Some(server), &mut clients, http_port, client_count, STATE_TIMEOUT);
    for client in &mut clients {
        let _ = client.terminate(Duration::from_secs(10));
    }
    wait_for_connection_count(Some(server), &mut [], http_port, 0, STATE_TIMEOUT);
}

fn assert_client_outcomes(profile: &Profile, outcomes: &[Value]) {
    assert_eq!(outcomes.len(), profile.client_count);
    let mut subjects = HashSet::with_capacity(outcomes.len());
    for result in outcomes {
        let subject = result["Subject"]
            .as_str()
            .expect("client result Subject must be a string");
        assert!(!subject.is_empty(), "client subject is empty: {result}");
        assert!(subjects.insert(subject), "duplicate client subject: {subject}");

        if result["Succeeded"].as_bool() == Some(true) {
            assert_clean_client_result(profile, result);
        } else {
            assert_eq!(
                profile.behavior,
                Behavior::Partition,
                "only partition may complete with an explicit disconnect: {result}"
            );
            let error = result["Error"]
                .as_str()
                .expect("failed partition result must include an error");
            let normalized = error.to_ascii_lowercase();
            assert!(
                normalized
                    .split_once("disconnected:")
                    .is_some_and(|(_, reason)| !reason.trim().is_empty()),
                "partition failure lacks a clean disconnect reason: {result}"
            );
        }
    }
}

fn assert_clean_client_result(profile: &Profile, result: &Value) {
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
            "clean-network conformance field {field} failed: {result}"
        );
    }
    assert!(result["Error"].is_null(), "successful client has Error: {result}");
    let pongs = result["Pongs"].as_u64().expect("client Pongs must be u64");
    let minimum = u64::try_from(profile.iterations).expect("iterations fit u64");
    if profile.soak_seconds == 0 && profile.behavior != Behavior::Partition {
        // The fixture advances only after the preceding sequence arrives and
        // reports its unique sequence set, so exact equality covers complete
        // unique sequence delivery with serial ordering.
        assert_eq!(pongs, minimum, "reliable ordered result mismatch: {result}");
    } else {
        assert!(pongs >= minimum, "soak delivered too few pongs: {result}");
    }
}

fn measurement(outcomes: &[Value]) -> ProfileMeasurement {
    let elapsed: Vec<u64> = outcomes
        .iter()
        .map(|result| {
            result["ElapsedMilliseconds"]
                .as_u64()
                .expect("successful client elapsed time must be u64")
        })
        .collect();
    if elapsed.is_empty() {
        return ProfileMeasurement {
            min_elapsed_ms: 0,
            max_elapsed_ms: 0,
        };
    }
    ProfileMeasurement {
        min_elapsed_ms: *elapsed.iter().min().expect("nonempty elapsed results"),
        max_elapsed_ms: *elapsed.iter().max().expect("nonempty elapsed results"),
    }
}

fn assert_server_state(profile: &Profile, outcomes: &[Value], state: &Value) {
    assert_eq!(state_u64(state, "ActiveConnections"), 0, "{state}");
    assert_eq!(state_u64(state, "AuthenticationFailures"), 0, "{state}");
    for field in ["FrameDecodeErrors", "TypedDecodeErrors", "UnknownMessageIds"] {
        assert_eq!(state_u64(state, field), 0, "{field} was nonzero: {state}");
    }

    let opened = state_u64(state, "ConnectionsOpened");
    let closed = state_u64(state, "ConnectionsClosed");
    assert!(opened >= closed, "closed connections exceed opened: {state}");
    assert_eq!(opened - closed, 0, "connection counters did not settle: {state}");

    let all_succeeded = outcomes
        .iter()
        .all(|result| result["Succeeded"].as_bool() == Some(true));
    if all_succeeded {
        assert_eq!(
            state_u64(state, "AuthenticatedSubjects"),
            u64::try_from(profile.client_count * 2).expect("subject count fits u64"),
            "authenticated subjects differ from clean conformance: {state}"
        );
        assert_eq!(
            state_u64(state, "ReadyClients"),
            u64::try_from(profile.client_count).expect("client count fits u64"),
            "ready client count differs from clean conformance: {state}"
        );
    }

    let bounded = u64::try_from(profile.client_count)
        .expect("client count fits u64")
        .saturating_mul(u64::try_from(profile.iterations).expect("iterations fit u64") + 128);
    for field in [
        "EngineEventsDropped",
        "ManagedEventsDropped",
        "TypedInboxMessagesDropped",
        "RawInboxMessagesDropped",
        "CommandBackpressure",
    ] {
        let value = state_u64(state, field);
        if profile.behavior == Behavior::Constrained {
            assert!(value <= bounded, "{field} exceeded bound {bounded}: {state}");
        } else {
            assert_eq!(value, 0, "{field} was nonzero: {state}");
        }
    }
}
