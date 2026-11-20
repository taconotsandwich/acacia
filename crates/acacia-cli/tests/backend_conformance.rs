#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "product_harness/build.rs"]
mod build;
#[path = "product_harness/display.rs"]
mod display;
#[path = "product_harness/http.rs"]
mod http;
// Spawning with extra arguments belongs to the impairment target; see the
// strict-in-exactly-one-target note in net_impairment.rs.
#[allow(dead_code)]
#[path = "product_harness/process.rs"]
mod process;
#[path = "backend_conformance/scenario.rs"]
mod scenario;
#[path = "product_harness/support.rs"]
mod support;

use std::{env, fs};

use build::{CargoLockSnapshot, assert_dependency_slices, build_cli, build_product};
use scenario::run_transport_scenario;
use support::{Transport, copy_dir_recursive, fixture_root, workspace_root};

#[test]
#[ignore = "builds and launches real Linux client and dedicated-server products"]
fn backend_conformance() {
    let workspace = workspace_root();
    let staged = support::staging_directory("backend-conformance");
    let project = staged.path().join("project");
    copy_dir_recursive(&fixture_root("backend-conformance"), &project);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);

    let cargo_lock = CargoLockSnapshot::capture(&workspace);
    build_cli(&workspace, &cargo_lock);
    build_product(&workspace, &project, false, &cargo_lock);
    build_product(&workspace, &project, true, &cargo_lock);

    let client_build = project.join("builds/x86_64-unknown-linux-gnu/dev");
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

    let display = display::Display::start(staged.path());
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
        &display,
        Transport::Quic,
        &client,
        &server,
        staged.path(),
        iterations,
        quic_soak_seconds,
    );
    run_transport_scenario(
        &display,
        Transport::WebSocket,
        &client,
        &server,
        staged.path(),
        iterations,
        websocket_soak_seconds,
    );
    cargo_lock.assert_unchanged();
}

#[test]
#[ignore = "opens a virtual Wayland compositor and two independent client connections"]
fn backend_conformance_display() {
    let logs = tempfile::tempdir().unwrap();
    let display = display::Display::start(logs.path());
    let connect = || {
        wayland_client::Connection::from_socket(
            std::os::unix::net::UnixStream::connect(display.socket()).unwrap(),
        )
        .unwrap()
    };
    let first = connect();
    let second = connect();
    first.roundtrip().unwrap();
    second.roundtrip().unwrap();
    drop(first);
    second.roundtrip().unwrap();
}
