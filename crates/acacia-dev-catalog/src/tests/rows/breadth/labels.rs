use std::collections::BTreeMap;

use acacia_dev_support::cargo_target::CargoTestTarget;

use super::{MAC_ONLY_PACKAGES, label};
use crate::{
    rows::{Capability, Host, Libtest, Row, RowKind, Suite},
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

fn labelled(row: Row) -> Result<(Host, &'static [&'static str]), String> {
    let cfgs = BTreeMap::from([(
        "fixture-winit".to_owned(),
        "tests `cfg(unix)` in src/lib.rs".to_owned(),
    )]);
    let mut fixture = catalog_step("fixture.worker", None, &["cargo", "build"]);
    fixture.host = "dev-only-host".to_owned();
    let tool = catalog_step("fixture.tool", None, &["cargo", "build"]);
    let mut rows = [row];
    label(&mut rows, &cfgs, &[fixture, tool])?;
    let [row] = rows;
    Ok((row.host, row.tiers))
}

#[test]
fn a_row_runs_once_unless_its_result_can_differ_by_host() {
    let any = Ok((Host::Any, &["any"][..]));
    let per_host = Ok((Host::PerHost, &["host"][..]));
    assert_eq!(labelled(row("fixture-ecs", Capability::None, &[])), any);
    assert_eq!(
        labelled(row(
            "fixture-ecs",
            Capability::DotnetToolchain,
            &["fixture.tool"]
        )),
        any
    );
    assert_eq!(
        labelled(row("fixture-winit", Capability::None, &[])),
        per_host
    );
    assert_eq!(
        labelled(row("fixture-ecs", Capability::GpuAdapter, &[])),
        per_host
    );
    assert_eq!(
        labelled(row("fixture-ecs", Capability::AudioOutputDevice, &[])),
        per_host
    );
    assert_eq!(
        labelled(row("fixture-ecs", Capability::None, &["fixture.worker"])),
        per_host
    );
}

#[test]
fn a_row_that_needs_an_apple_platform_runs_on_the_mac() {
    let mac = Ok((Host::MacOsAarch64, &["macos"][..]));
    assert_eq!(
        labelled(row("fixture-winit", Capability::MetalToolchain, &[])),
        mac
    );
    for package in MAC_ONLY_PACKAGES {
        assert_eq!(labelled(row(package, Capability::None, &[])), mac);
    }
}

#[test]
fn a_row_cannot_wait_for_an_unknown_step() {
    let error = labelled(row("fixture-ecs", Capability::None, &["fixture.missing"])).unwrap_err();
    assert!(error.contains("fixture.missing"), "{error}");
}
