#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "product_harness/build.rs"]
mod build;
#[path = "product_harness/display.rs"]
mod display;
// The shared product harness serves two test targets and each uses a subset:
// impairment reads /state rather than /metrics and stays on QUIC. Every
// harness module stays strict in exactly one target, so an item that no
// target uses still fails the warnings ratchet.
#[allow(dead_code)]
#[path = "product_harness/http.rs"]
mod http;
#[path = "net_impairment/netns.rs"]
mod netns;
#[path = "net_impairment/partition.rs"]
mod partition;
#[path = "product_harness/prepared.rs"]
mod prepared;
#[path = "product_harness/process.rs"]
mod process;
#[path = "net_impairment/profile.rs"]
mod profile;
#[path = "net_impairment/scenario.rs"]
mod scenario;
#[allow(dead_code)]
#[path = "product_harness/support.rs"]
mod support;

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use build::CargoLockSnapshot;
use process::ProcessGuard;
use scenario::ProfileMeasurement;
use support::{Transport, free_service_ports, workspace_root};

const CHILD_SENTINEL_ENV: &str = "ACACIA_NET_IMPAIRMENT_CHILD";
const CHILD_PROFILE_ENV: &str = "ACACIA_NET_IMPAIRMENT_PROFILE";
const CHILD_CLIENT_ENV: &str = "ACACIA_NET_IMPAIRMENT_CLIENT";
const CHILD_SERVER_ENV: &str = "ACACIA_NET_IMPAIRMENT_SERVER";
const CHILD_STAGING_ENV: &str = "ACACIA_NET_IMPAIRMENT_STAGING";
const RESULT_MARKER: &str = "ACACIA_NET_IMPAIRMENT_RESULT ";

#[test]
#[ignore = "builds products and runs Linux QUIC scenarios under tc netem"]
fn net_impairment() {
    netns::preflight();
    let workspace = workspace_root();
    let staged = support::staging_directory("net-impairment");
    let products = prepared::prepare(&workspace, staged.path());
    let cargo_lock = CargoLockSnapshot::capture(&workspace);
    let client = &products.client;
    let server = &products.server;
    let child_logs = products.root.join("child-logs");
    let scenario_staging = products.root.join("profiles");
    fs::create_dir_all(&child_logs).expect("create child log directory");
    fs::create_dir_all(&scenario_staging).expect("create profile staging directory");

    for selected in profile::selected() {
        run_profile_child(
            selected,
            &workspace,
            client,
            server,
            &scenario_staging,
            &child_logs,
        );
    }
    cargo_lock.assert_unchanged();
}

#[test]
#[ignore = "re-executed by net_impairment inside a private namespace"]
fn net_impairment_child() {
    let sentinel = match env::var(CHILD_SENTINEL_ENV) {
        Err(env::VarError::NotPresent) => return,
        Ok(value) => value,
        Err(env::VarError::NotUnicode(value)) => {
            panic!("{CHILD_SENTINEL_ENV} is not Unicode: {value:?}")
        }
    };
    assert_eq!(sentinel, "1", "{CHILD_SENTINEL_ENV} must be exactly \"1\"");

    let mut selected = *profile::required(&required_env(CHILD_PROFILE_ENV));
    selected.soak_seconds = 0;
    let client = required_file(CHILD_CLIENT_ENV);
    let server = required_file(CHILD_SERVER_ENV);
    let staging = required_directory(CHILD_STAGING_ENV);

    netns::bring_loopback_up();
    let (http_port, network_port) = free_service_ports(Transport::Quic);
    let qdisc = netns::NetemGuard::apply(&selected, network_port);
    let measured = scenario::run_profile(
        &selected,
        &client,
        &server,
        &staging,
        http_port,
        network_port,
        &qdisc,
        false,
    );
    println!(
        "{RESULT_MARKER}{} {}",
        selected.name,
        serde_json::json!({
            "min_elapsed_ms": measured.min_elapsed_ms,
            "max_elapsed_ms": measured.max_elapsed_ms,
        })
    );
}

#[allow(clippy::too_many_arguments)]
fn run_profile_child(
    selected: &profile::Profile,
    workspace: &Path,
    client: &Path,
    server: &Path,
    scenario_staging: &Path,
    log_dir: &Path,
) -> ProfileMeasurement {
    let current_exe = env::current_exe().expect("resolve net impairment test executable");
    let arguments = vec![
        OsString::from("--user"),
        OsString::from("--map-root-user"),
        OsString::from("--net"),
        OsString::from("--"),
        current_exe.into_os_string(),
        OsString::from("--exact"),
        OsString::from("--ignored"),
        OsString::from("--nocapture"),
        OsString::from("net_impairment_child"),
    ];
    let variables = [
        (CHILD_SENTINEL_ENV, "1".to_string()),
        (CHILD_PROFILE_ENV, selected.name.to_string()),
        (CHILD_CLIENT_ENV, client.display().to_string()),
        (CHILD_SERVER_ENV, server.display().to_string()),
        (CHILD_STAGING_ENV, scenario_staging.display().to_string()),
    ];
    let mut child = ProcessGuard::spawn_with_args(
        Path::new("unshare"),
        &arguments,
        workspace,
        log_dir,
        &format!("profile-{}", selected.name),
        &variables,
    );
    let status = child
        .wait_timeout(selected.child_timeout())
        .unwrap_or_else(|| {
            panic!(
                "profile {:?} child {} timed out\n{}",
                selected.name,
                child.pid(),
                child.logs()
            )
        });
    let measured = read_result_marker(&child, selected.name);
    assert!(
        status.success(),
        "profile {:?} child failed with {status}\n{}",
        selected.name,
        child.logs()
    );
    measured
}

fn read_result_marker(child: &ProcessGuard, profile_name: &str) -> ProfileMeasurement {
    let stdout = fs::read_to_string(&child.stdout_path).expect("read profile child stdout");
    // libtest writes `test <name> ... ` with no trailing newline before the
    // child's own `--nocapture` output, so the marker shares a line with it
    // rather than starting one.
    let markers: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.find(RESULT_MARKER).map(|start| &line[start..]))
        .collect();
    assert_eq!(
        markers.len(),
        1,
        "profile child must print exactly one result marker\n{}",
        child.logs()
    );
    let prefix = format!("{RESULT_MARKER}{profile_name} ");
    let payload = markers[0].strip_prefix(&prefix).unwrap_or_else(|| {
        panic!(
            "profile child printed a marker for the wrong profile: {:?}\n{}",
            markers[0],
            child.logs()
        )
    });
    let result: serde_json::Value = serde_json::from_str(payload)
        .unwrap_or_else(|error| panic!("invalid profile marker ({error}): {payload}"));
    ProfileMeasurement {
        min_elapsed_ms: result["min_elapsed_ms"]
            .as_u64()
            .expect("profile marker min_elapsed_ms must be u64"),
        max_elapsed_ms: result["max_elapsed_ms"]
            .as_u64()
            .expect("profile marker max_elapsed_ms must be u64"),
    }
}

fn required_env(name: &str) -> String {
    env::var(name).unwrap_or_else(|error| panic!("{name} is required in child: {error}"))
}

fn required_file(name: &str) -> PathBuf {
    let path = PathBuf::from(required_env(name));
    assert!(path.is_file(), "{name} is not a file: {}", path.display());
    path
}

fn required_directory(name: &str) -> PathBuf {
    let path = PathBuf::from(required_env(name));
    assert!(
        path.is_dir(),
        "{name} is not a directory: {}",
        path.display()
    );
    path
}
