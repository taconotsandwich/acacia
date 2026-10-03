use std::{collections::BTreeMap, time::Duration};

use super::*;
use crate::{
    cargo_inventory::{InventoryKind, InventoryPackage, InventoryTarget},
    cargo_target::CargoTestTarget,
    import_artifacts::IMPORT_FIXTURE_WORKER,
    rows::{Host, Libtest, Suite, BUILD_IMPORT_WORKER_FIXTURE},
    verify::{HostPlatform, StepKind},
};

fn libtest_row(capability: Capability, target: CargoTestTarget) -> Row {
    Row {
        id: "breadth.acacia-alpha.fixture",
        name: "fixture",
        args: vec!["test", "-p", "acacia-alpha", "--lib"],
        timeout: 120,
        host: Some(Host::MacOsAarch64),
        env: vec![("CARGO_BUILD_JOBS", "4")],
        workspace_env: Vec::new(),
        executables: Vec::new(),
        after: Vec::new(),
        waits: &[],
        kind: RowKind::Libtest(Libtest {
            package_wide: false,
            suites: vec![Suite {
                package: "acacia-alpha",
                target,
                lib_runner: None,
            }],
            capability,
        }),
    }
}

#[test]
fn steps_keep_the_row_fixture_capability_and_resource_wiring() {
    let mut sibling = libtest_row(Capability::DotnetToolchain, CargoTestTarget::Lib);
    sibling.executables.push(IMPORT_FIXTURE_WORKER);
    sibling.after.push(BUILD_IMPORT_WORKER_FIXTURE);
    let step = breadth_step(&sibling).unwrap();
    assert_eq!(step.id.as_str(), sibling.id);
    assert_eq!(step.required_artifacts[0].path, IMPORT_FIXTURE_WORKER);
    assert_eq!(step.dependencies, vec![BUILD_IMPORT_WORKER_FIXTURE]);
    assert!(step.workspace_env.is_empty());
    assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::MacOsAarch64));
    assert_eq!(step.timeout, Duration::from_secs(120));
    assert_eq!(step.scheduling_resources(), vec![StepResource::DotnetOutput]);
    assert!(matches!(
        step.evidence_policy,
        EvidencePolicy::LibtestTarget(_)
    ));

    let gpu = breadth_step(&libtest_row(Capability::GpuAdapter, CargoTestTarget::Lib)).unwrap();
    assert!(matches!(
        gpu.evidence_policy,
        EvidencePolicy::RequiredCapability(_)
    ));
    assert!(gpu.scheduling_resources().is_empty());
}

#[test]
fn generated_steps_reject_stale_targets() {
    let package = InventoryPackage {
        features: BTreeMap::from([("default".to_owned(), Vec::new())]),
        dependency_features: BTreeMap::new(),
        dependency_available_features: BTreeMap::new(),
        targets: vec![InventoryTarget {
            name: "acacia_alpha".to_owned(),
            target_kind: "lib".to_owned(),
            kind: InventoryKind::Library,
            required_features: Default::default(),
            source_feature_gate: None,
            tested_by_default: true,
            benched_by_default: false,
            uses_libtest_harness: true,
            doctest: true,
        }],
    };
    let inventory = CargoInventory {
        packages: BTreeMap::from([("acacia-alpha".to_owned(), package)]),
    };
    let mut stale = libtest_row(
        Capability::None,
        CargoTestTarget::IntegrationTest("missing"),
    );
    stale.args = vec!["test", "-p", "acacia-alpha", "--test", "missing"];
    assert!(generate_steps(&inventory, &[stale])
        .unwrap_err()
        .contains("no target matching"));
}

#[test]
fn the_sibling_staging_step_leads_the_generated_catalog() {
    let steps = crate::verify::verify_steps::breadth_steps();
    let staging = &steps[0];
    assert_eq!(staging.id.as_str(), BUILD_IMPORT_WORKER_FIXTURE);
    assert_eq!(staging.required_artifacts.len(), 1);
    assert!(staging.no_cache);
    assert_eq!(
        staging.kind,
        StepKind::HostRequired(HostPlatform::MacOsAarch64)
    );
    assert!(steps[1..]
        .iter()
        .all(|step| step.id.as_str().starts_with("breadth.")));
}
