#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "product_harness/build.rs"]
mod build;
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

use build::{assert_dependency_slices, build_cli, build_product, CargoLockSnapshot};
use scenario::{require_virtual_display_wrapper, run_transport_scenario};
use support::{copy_dir_recursive, fixture_root, workspace_root, Transport};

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
    copy_dir_recursive(&fixture_root("backend-conformance"), &project);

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
