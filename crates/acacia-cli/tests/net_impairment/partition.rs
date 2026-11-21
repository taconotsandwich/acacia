use std::{
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{
    http::try_http_request,
    netns::NetemGuard,
    process::ProcessGuard,
    profile::Profile,
    scenario::{state_u64, wait_for_connection_count},
};

pub(super) fn run(
    profile: &Profile,
    server: &mut ProcessGuard,
    clients: &mut [ProcessGuard],
    http_port: u16,
    qdisc: &NetemGuard,
    partition_duration: Duration,
    state_timeout: Duration,
) {
    wait_for_connection_count(server, http_port, profile.client_count, state_timeout);
    let dropped_before = qdisc.dropped_packets();
    let partition_started = (!partition_duration.is_zero()).then(Instant::now);
    qdisc.activate_partition(profile);
    qdisc.wait_for_additional_drop(dropped_before, Duration::from_secs(10));
    if let Some(started) = partition_started {
        let remaining = partition_duration.saturating_sub(started.elapsed());
        if !remaining.is_zero() {
            thread::sleep(remaining);
        }
    }
    qdisc.lift_partition();
    wait_for_partition_recovery(
        server,
        clients,
        http_port,
        profile.client_count,
        state_timeout,
    );
}

fn wait_for_partition_recovery(
    server: &mut ProcessGuard,
    clients: &mut [ProcessGuard],
    http_port: u16,
    expected: usize,
    timeout: Duration,
) {
    let expected = u64::try_from(expected).expect("connection count fits u64");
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
            let active = state_u64(&last, "ActiveConnections");
            let opened = state_u64(&last, "ConnectionsOpened");
            let closed = state_u64(&last, "ConnectionsClosed");
            if opened >= closed && active == expected && opened - closed == expected {
                return;
            }
        }
        let mut finished = 0;
        for client in clients.iter_mut() {
            if client.try_wait().is_some() {
                finished += 1;
            }
        }
        if finished == clients.len() {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "partition clients neither recovered nor exited within {timeout:?}: {last}\n{}",
        server.logs()
    );
}
