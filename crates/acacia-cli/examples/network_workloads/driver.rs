#[path = "../../tests/product_harness/build.rs"]
mod build;
#[path = "../../tests/product_harness/display.rs"]
mod display;
#[path = "../../tests/product_harness/http.rs"]
mod http;
#[path = "../../tests/product_harness/prepared.rs"]
mod prepared;
#[path = "../../tests/product_harness/process.rs"]
mod process;
// Each shared fixture helper remains strict in its owning correctness target.
#[path = "../../tests/backend_conformance/scenario.rs"]
mod conformance;
#[path = "../../tests/net_impairment/netns.rs"]
mod netns;
#[path = "../../tests/net_impairment/partition.rs"]
mod partition;
#[allow(dead_code)]
#[path = "../../tests/net_impairment/profile.rs"]
mod profile;
#[path = "../../tests/net_impairment/scenario.rs"]
mod scenario;
#[allow(dead_code)]
#[path = "../../tests/product_harness/support.rs"]
mod support;

use acacia_benchmark_support::{record_measurement, set_case};
use serde_json::Value;
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use support::Transport;

const RESULT_MARKER: &str = "ACACIA_NETWORK_BENCH_PROFILE ";
const PROFILES: [&str; 13] = [
    "baseline",
    "latency",
    "loss",
    "constrained",
    "partition",
    "burst-loss",
    "reorder",
    "duplicate",
    "corrupt",
    "asymmetric-rate",
    "mtu-1280",
    "higher-client-count",
    "long-soak",
];

pub(super) fn main() {
    let arguments: Vec<_> = env::args().skip(1).collect();
    match arguments.as_slice() {
        [command, workspace, destination] if command == "prepare" => {
            let _ = prepared::prepare(Path::new(workspace), Path::new(destination));
        }
        [command, destination] if command == "run" => run(Path::new(destination)),
        [command, destination, name, logs] if command == "child-profile" => {
            child_profile(Path::new(destination), name, Path::new(logs));
        }
        _ => panic!("expected prepare ROOT DEST, run DEST, or child-profile DEST NAME LOGS"),
    }
}

fn run(destination: &Path) {
    let products = prepared::load(destination);
    if std::panic::catch_unwind(netns::preflight).is_err() {
        eprintln!("ACACIA_BENCH_UNAVAILABLE:linux-network-isolation");
        std::process::exit(2);
    }
    let output =
        PathBuf::from(env::var_os("ACACIA_BENCH_OUTPUT").expect("run through just bench run"));
    let logs = output.with_extension("network-logs");
    fs::create_dir_all(&logs).expect("create network benchmark logs");
    let mut report = serde_json::Map::new();
    let mut baseline_max = None;
    let mut latency_min = None;
    for name in PROFILES {
        let measured = run_profile_child(&products.root, name, &logs);
        let minimum = measured["min_elapsed_ms"]
            .as_u64()
            .expect("profile minimum missing");
        let maximum = measured["max_elapsed_ms"]
            .as_u64()
            .expect("profile maximum missing");
        if name == "baseline" {
            baseline_max = Some(maximum);
        }
        if name == "latency" {
            latency_min = Some(minimum);
        }
        set_case(&format!("network.impairment.{name}"));
        record_measurement("nanoseconds", maximum as f64 * 1_000_000.0);
        report.insert(name.into(), measured);
    }
    let signed_delta_ns =
        (i128::from(latency_min.unwrap()) - i128::from(baseline_max.unwrap())) * 1_000_000;
    set_case("network.impairment.netem-delta");
    record_measurement("nanoseconds", signed_delta_ns.max(0) as f64);
    report.insert(
        "netem-delta".into(),
        serde_json::json!({"signed_nanoseconds": signed_delta_ns.to_string()}),
    );
    let display = display::Display::start(&logs);
    for transport in [Transport::Quic, Transport::WebSocket] {
        let outcomes = conformance::run_transport_scenario(
            &display,
            transport,
            &products.client,
            &products.server,
            &logs,
            16,
            15,
        );
        let elapsed = outcomes
            .iter()
            .map(|result| {
                result["ElapsedMilliseconds"]
                    .as_u64()
                    .expect("soak elapsed time missing")
            })
            .max()
            .unwrap();
        set_case(&format!("network.soak.{}", transport.name()));
        record_measurement("nanoseconds", elapsed as f64 * 1_000_000.0);
        report.insert(
            format!("soak-{}", transport.name()),
            serde_json::json!(outcomes),
        );
    }
    fs::write(
        output.with_extension("network.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .expect("retain raw signed network observations");
}

fn run_profile_child(destination: &Path, name: &str, logs: &Path) -> Value {
    let executable = env::current_exe().expect("retained benchmark executable");
    let arguments = vec![
        OsString::from("--user"),
        OsString::from("--map-root-user"),
        OsString::from("--net"),
        OsString::from("--"),
        executable.into_os_string(),
        OsString::from("child-profile"),
        destination.as_os_str().into(),
        name.into(),
        logs.as_os_str().into(),
    ];
    let mut child = process::ProcessGuard::spawn_with_args(
        Path::new("unshare"),
        &arguments,
        destination,
        logs,
        &format!("profile-{name}"),
        &[],
    );
    let status = child
        .wait_timeout(profile::lookup(name).child_timeout())
        .unwrap_or_else(|| panic!("profile {name} child timed out\n{}", child.logs()));
    assert!(
        status.success(),
        "profile {name} failed: {status}\n{}",
        child.logs()
    );
    let stdout = fs::read_to_string(&child.stdout_path).expect("read profile child result");
    let result = stdout
        .lines()
        .find_map(|line| line.strip_prefix(RESULT_MARKER))
        .unwrap_or_else(|| panic!("profile {name} result missing\n{}", child.logs()));
    serde_json::from_str(result).expect("parse profile child result")
}

fn child_profile(destination: &Path, name: &str, logs: &Path) {
    let products = prepared::load(destination);
    let selected = profile::lookup(name);
    netns::bring_loopback_up();
    let (http_port, network_port) = support::free_service_ports(Transport::Quic);
    let qdisc = netns::NetemGuard::apply(selected, network_port);
    let measured = scenario::run_profile(
        selected,
        &products.client,
        &products.server,
        logs,
        http_port,
        network_port,
        &qdisc,
        true,
    );
    println!(
        "{RESULT_MARKER}{}",
        serde_json::json!({
            "min_elapsed_ms": measured.min_elapsed_ms, "max_elapsed_ms": measured.max_elapsed_ms,
        })
    );
}
