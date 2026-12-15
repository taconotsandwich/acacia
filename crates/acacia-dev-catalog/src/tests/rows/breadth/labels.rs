use std::collections::BTreeMap;

use acacia_dev_support::cargo_target::CargoTestTarget;

use super::{BreadthPolicyError, MAC_ONLY_PACKAGES, label};
use crate::{
    rows::{Capability, Host, Libtest, Row, RowKind, RowsError, Suite},
    test_support::catalog_step,
};

fn row(package: &'static str, capability: Capability, waits: &'static [&'static str]) -> Row {
    Row {
        id: "breadth.fixture",
        name: "fixture breadth tests",
        args: vec!["test", "-p", package],
        timeout: 600,
        host: Host::PerHost,
        tiers: &["host"],
        env: Vec::new(),
        workspace_env: Vec::new(),
        waits,
        kind: RowKind::Libtest(Libtest {
            package_wide: true,
            suites: vec![Suite {
                package,
                target: CargoTestTarget::Lib,
                lib_runner: None,
            }],
            capability,
        }),
    }
}

fn labelled(row: Row) -> Result<(Host, &'static [&'static str]), RowsError> {
    let cfgs = BTreeMap::from([
        ("acacia-winit".to_owned(), "tests `cfg(unix)` in src/lib.rs".to_owned()),
        ("acacia-editor".to_owned(), "tests `cfg(unix)` in src/lib.rs".to_owned()),
    ]);
    let mut fixture = catalog_step("fixture.worker", None, &["cargo", "build"]);
    fixture.host = "dev-only-host".to_owned();
    let mut dev_any = catalog_step("fixture.dev_any", None, &["cargo", "build"]);
    dev_any.host = "any-dev-only-host".to_owned();
    let tool = catalog_step("fixture.tool", None, &["cargo", "build"]);
    let mut rows = [row];
    label(&mut rows, &cfgs, &[fixture, dev_any, tool])?;
    let [row] = rows;
    Ok((row.host, row.tiers))
}

#[test]
fn a_row_runs_once_unless_its_result_can_differ_by_host() {
    let any = (Host::Any, &["any"][..]);
    let per_host = (Host::PerHost, &["host"][..]);
    assert_eq!(labelled(row("acacia-ecs", Capability::None, &[])).unwrap(), any);
    assert_eq!(
        labelled(row("acacia-ecs", Capability::DotnetToolchain, &["fixture.tool"])).unwrap(),
        any
    );
    assert_eq!(labelled(row("acacia-winit", Capability::None, &[])).unwrap(), per_host);
    assert_eq!(
        labelled(row("acacia-ecs", Capability::GpuAdapter, &[])).unwrap(),
        per_host
    );
    assert_eq!(
        labelled(row("acacia-ecs", Capability::AudioOutputDevice, &[])).unwrap(),
        per_host
    );
    assert_eq!(
        labelled(row("acacia-ecs", Capability::None, &["fixture.worker"])).unwrap(),
        per_host
    );
}

#[test]
fn a_dev_only_row_splits_between_any_dev_only_host_and_dev_only_host() {
    let any_dev = (Host::AnyDevOnlyHost, &["any-dev-only-host"][..]);
    let dev_only = (Host::DevOnlyHost, &["dev-only-host"][..]);
    assert_eq!(labelled(row("acacia-gltf", Capability::None, &[])).unwrap(), any_dev);
    assert_eq!(
        labelled(row("acacia-gltf", Capability::DotnetToolchain, &["fixture.dev_any"])).unwrap(),
        any_dev
    );
    assert_eq!(labelled(row("acacia-editor", Capability::None, &[])).unwrap(), dev_only);
    assert_eq!(
        labelled(row("acacia-gltf", Capability::GpuAdapter, &[])).unwrap(),
        dev_only
    );
    assert_eq!(
        labelled(row("acacia-gltf", Capability::AudioOutputDevice, &[])).unwrap(),
        dev_only
    );
    assert_eq!(
        labelled(row("acacia-gltf", Capability::None, &["fixture.worker"])).unwrap(),
        dev_only
    );
    assert_eq!(
        labelled(row("acacia-video-fixtures", Capability::None, &[])).unwrap(),
        dev_only
    );
}

#[test]
fn a_row_that_needs_an_apple_platform_runs_on_the_mac() {
    let mac = (Host::MacOsAarch64, &["macos"][..]);
    assert_eq!(
        labelled(row("acacia-winit", Capability::MetalToolchain, &[])).unwrap(),
        mac
    );
    for package in MAC_ONLY_PACKAGES {
        assert_eq!(labelled(row(package, Capability::None, &[])).unwrap(), mac);
    }
}

#[test]
fn a_row_cannot_wait_for_an_unknown_step() {
    let error = labelled(row("acacia-ecs", Capability::None, &["fixture.missing"])).unwrap_err();
    assert!(
        matches!(
            &error,
            RowsError::BreadthPolicy(BreadthPolicyError::UnknownWaitStep { row_id, wait_step })
                if row_id == "breadth.fixture" && wait_step == "fixture.missing"
        ),
        "{error}"
    );
}
