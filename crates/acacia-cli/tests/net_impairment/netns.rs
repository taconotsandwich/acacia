use std::{
    net::{TcpListener, UdpSocket},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use super::{profile::Profile, support::Transport};

const LOOPBACK: &str = "lo";

pub(super) fn preflight() {
    let mut user_namespace = namespace_command();
    user_namespace.arg("true");
    checked_output("create mapped user and network namespaces", &mut user_namespace);

    let mut loopback = namespace_command();
    loopback.args(["ip", "link", "set", LOOPBACK, "up"]);
    checked_output("bring loopback up in a private network namespace", &mut loopback);

    let mut netem = namespace_command();
    netem.args([
        "sh",
        "-c",
        "ip link set lo up && tc qdisc add dev lo root netem delay 1ms && tc qdisc del dev lo root",
    ]);
    checked_output("create and remove a netem qdisc", &mut netem);

    let mut display = namespace_command();
    display.args(["kwin_wayland", "--help"]);
    checked_output(
        "find the virtual Wayland compositor inside the private namespaces",
        &mut display,
    );
}

pub(super) fn bring_loopback_up() {
    let mut command = Command::new("ip");
    command.args(["link", "set", LOOPBACK, "up"]);
    checked_output("bring private loopback up", &mut command);
}

/// An HTTP and a network port of the private loopback. Nothing else runs in the namespace, so the
/// ports stay free until the server binds them, and the packet filter can name one before that.
pub(super) fn free_service_ports(transport: Transport) -> (u16, u16) {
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

pub(super) struct NetemGuard;

impl NetemGuard {
    pub(super) fn apply(profile: &Profile, game_port: u16) -> Self {
        if let Some(mtu) = profile.loopback_mtu {
            let mut command = Command::new("ip");
            command.args(["link", "set", LOOPBACK, "mtu"]);
            command.arg(mtu.to_string());
            checked_output("set private loopback MTU", &mut command);
            assert_loopback_mtu(mtu);
        }

        let mut root = Command::new("tc");
        root.args(["qdisc", "add", "dev", LOOPBACK, "root", "handle", "1:", "prio"]);
        checked_output("install loopback priority qdisc", &mut root);

        let mut netem = Command::new("tc");
        netem.args([
            "qdisc", "add", "dev", LOOPBACK, "parent", "1:3", "handle", "30:", "netem",
        ]);
        netem.args(profile.setup_qdisc_args());
        checked_output("install classified netem qdisc", &mut netem);

        let mut filter = Command::new("tc");
        filter.args([
            "filter", "add", "dev", LOOPBACK, "protocol", "ip", "parent", "1:", "u32", "match", "ip", "protocol", "17",
            "0xff", "match", "ip", "dport",
        ]);
        filter.arg(game_port.to_string());
        filter.args(["0xffff", "flowid", "1:3"]);
        checked_output("classify the QUIC destination port", &mut filter);

        let guard = Self;
        guard.assert_applied(profile.setup_qdisc_fragments());
        guard.assert_filter();
        guard
    }

    pub(super) fn lift_partition(&self) {
        self.change(&["loss", "0%"]);
        let qdiscs = self.qdisc_output();
        assert!(
            !qdiscs.to_ascii_lowercase().contains("loss 100%"),
            "partition remained active after the in-place qdisc change:\n{qdiscs}"
        );
    }

    pub(super) fn activate_partition(&self, profile: &Profile) {
        self.change(profile.qdisc_args);
        self.assert_applied(profile.qdisc_fragments);
    }

    pub(super) fn dropped_packets(&self) -> u64 {
        let statistics = self.qdisc_statistics();
        netem_dropped_packets(&statistics)
            .unwrap_or_else(|| panic!("netem dropped-packet counter is missing:\n{statistics}"))
    }

    pub(super) fn wait_for_additional_drop(&self, before: u64, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut last = String::new();
        while Instant::now() < deadline {
            last = self.qdisc_statistics();
            if netem_dropped_packets(&last).is_some_and(|dropped| dropped > before) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("netem did not add a classified partition drop above {before} within {timeout:?}:\n{last}");
    }

    fn change(&self, arguments: &[&str]) {
        let mut command = Command::new("tc");
        command.args([
            "qdisc", "change", "dev", LOOPBACK, "parent", "1:3", "handle", "30:", "netem",
        ]);
        command.args(arguments);
        checked_output("change classified netem qdisc in place", &mut command);
    }

    fn assert_applied(&self, expected_fragments: &[&str]) {
        let qdiscs = self.qdisc_output();
        let normalized = qdiscs.to_ascii_lowercase();
        assert!(
            normalized.contains("qdisc prio 1:"),
            "priority qdisc is not active on loopback:\n{qdiscs}"
        );
        assert!(
            normalized.contains("qdisc netem 30:"),
            "expected netem qdisc handle 30: is not active on loopback:\n{qdiscs}"
        );
        for fragment in expected_fragments {
            assert!(
                normalized.contains(&fragment.to_ascii_lowercase()),
                "netem qdisc does not contain expected profile fragment {fragment:?}:\n{qdiscs}"
            );
        }
    }

    fn assert_filter(&self) {
        let mut command = Command::new("tc");
        command.args(["filter", "show", "dev", LOOPBACK, "parent", "1:"]);
        let filters = checked_output("inspect loopback traffic-control filters", &mut command);
        assert!(
            filters.to_ascii_lowercase().contains("flowid 1:3"),
            "QUIC classification filter is not attached to band 3:\n{filters}"
        );
    }

    fn qdisc_output(&self) -> String {
        let mut command = Command::new("tc");
        command.args(["qdisc", "show", "dev", LOOPBACK]);
        checked_output("inspect loopback qdiscs", &mut command)
    }

    fn qdisc_statistics(&self) -> String {
        let mut command = Command::new("tc");
        command.args(["-s", "qdisc", "show", "dev", LOOPBACK]);
        checked_output("inspect loopback qdisc statistics", &mut command)
    }
}

fn netem_dropped_packets(statistics: &str) -> Option<u64> {
    let mut in_netem = false;
    for line in statistics.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("qdisc ") {
            in_netem = trimmed.starts_with("qdisc netem 30:");
            continue;
        }
        if in_netem && let Some((_, suffix)) = trimmed.split_once("dropped ") {
            let value = suffix.split(',').next()?;
            return value.parse::<u64>().ok();
        }
    }
    None
}

impl Drop for NetemGuard {
    fn drop(&mut self) {
        let _ = Command::new("tc")
            .args(["qdisc", "del", "dev", LOOPBACK, "root"])
            .output();
    }
}

fn assert_loopback_mtu(expected: u16) {
    let mut command = Command::new("ip");
    command.args(["-o", "link", "show", "dev", LOOPBACK]);
    let output = checked_output("inspect private loopback MTU", &mut command);
    assert!(
        output.contains(&format!("mtu {expected} ")),
        "loopback MTU is not {expected}:\n{output}"
    );
}

fn namespace_command() -> Command {
    let mut command = Command::new("unshare");
    command.args(["--user", "--map-root-user", "--net", "--"]);
    command
}

fn checked_output(label: &str, command: &mut Command) -> String {
    let description = format!("{command:?}");
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("{label}: failed to launch {description}: {error}"));
    assert!(
        output.status.success(),
        "{label}: {description} exited with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap_or_else(|error| panic!("{label}: stdout is not UTF-8: {error}"))
}
