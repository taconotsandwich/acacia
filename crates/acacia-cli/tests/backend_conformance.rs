#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "product_harness/build.rs"]
mod build;
#[path = "product_harness/display.rs"]
mod display;
#[path = "product_harness/http.rs"]
mod http;
#[path = "product_harness/prepared.rs"]
mod prepared;
// Spawning with extra arguments belongs to the impairment target; see the
// strict-in-exactly-one-target note in net_impairment.rs.
#[allow(dead_code)]
#[path = "product_harness/process.rs"]
mod process;
#[path = "backend_conformance/scenario.rs"]
mod scenario;
#[path = "product_harness/support.rs"]
mod support;

use build::CargoLockSnapshot;
use scenario::run_transport_scenario;
use support::{Transport, workspace_root};

#[test]
#[ignore = "builds and launches real Linux client and dedicated-server products"]
fn backend_conformance() {
    let workspace = workspace_root();
    let staged = support::staging_directory("backend-conformance");
    let products = prepared::prepare(&workspace, staged.path());
    let cargo_lock = CargoLockSnapshot::capture(&workspace);
    let client = &products.client;
    let server = &products.server;
    let display = display::Display::start(&products.root);
    let iterations = 16;

    let _ = run_transport_scenario(
        &display,
        Transport::Quic,
        client,
        server,
        &products.root,
        iterations,
        0,
    );
    let _ = run_transport_scenario(
        &display,
        Transport::WebSocket,
        client,
        server,
        &products.root,
        iterations,
        0,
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
