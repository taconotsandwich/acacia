use std::collections::BTreeMap;

use super::*;
use crate::{
    cargo_hack::matrix::{self, Package},
    cargo_inventory::{InventoryKind, InventoryPackage, InventoryTarget},
    rows::feature_row,
    verify::{HostPlatform, StepKind},
};

fn inventory() -> CargoInventory {
    CargoInventory {
        packages: ["acacia-fs", "acacia-paths"]
            .into_iter()
            .map(|name| {
                (
                    name.to_owned(),
                    InventoryPackage {
                        features: if name == "acacia-fs" {
                            BTreeMap::from([
                                ("default".to_owned(), vec!["std".to_owned()]),
                                ("std".to_owned(), Vec::new()),
                            ])
                        } else {
                            BTreeMap::new()
                        },
                        dependency_features: BTreeMap::new(),
                        dependency_available_features: BTreeMap::new(),
                        targets: vec![InventoryTarget {
                            name: name.to_owned(),
                            target_kind: "lib".to_owned(),
                            kind: InventoryKind::Library,
                            required_features: Default::default(),
                            source_feature_gate: None,
                            tested_by_default: true,
                            benched_by_default: true,
                            uses_libtest_harness: true,
                            doctest: true,
                        }],
                    },
                )
            })
            .collect(),
    }
}

#[test]
fn metadata_packages_become_isolated_compile_only_steps_on_each_desktop_target() {
    let steps = generate_steps(&inventory()).unwrap();
    assert_eq!(steps.len(), 6);
    for step in &steps {
        assert!(step.disposable_source);
        assert!(step.args.contains(&"--each-feature"));
        assert!(step.args.contains(&"--no-dev-deps"));
        assert!(step.args.contains(&"--lib"));
        assert!(!step.args.contains(&"--offline"));
        assert!(!step.args.contains(&"--all-targets"));
        assert!(matches!(step.evidence_policy, EvidencePolicy::CompileOnly));
        assert_eq!(
            step.scheduling_resources(),
            vec![StepResource::FeatureCoverage]
        );
        assert!(step
            .workspace_env
            .contains(&("CARGO_TARGET_DIR", crate::cargo_hack::TARGET_DIR)));
        assert!(
            step.configuration_error().is_none(),
            "{:?}",
            step.configuration_error()
        );
        let target = step
            .args
            .windows(2)
            .find(|pair| pair[0] == "--target")
            .unwrap()[1];
        assert!(step.id.as_str().contains(target));
    }
}

#[test]
fn editor_packages_have_only_the_two_supported_native_host_checks() {
    let features = BTreeMap::new();
    let package = Package {
        name: "acacia-editor",
        features: &features,
        library: true,
    };
    let steps = matrix::package_checks(&package)
        .unwrap()
        .into_iter()
        .filter(|check| check.mode == "each")
        .map(|check| feature_step(&feature_row(package.name, check)))
        .collect::<Vec<_>>();
    assert_eq!(steps.len(), 2);
    assert_eq!(
        steps[0].kind,
        StepKind::HostRequired(HostPlatform::LinuxX86_64)
    );
    assert_eq!(
        steps[1].kind,
        StepKind::HostRequired(HostPlatform::MacOsAarch64)
    );
}

#[test]
fn raw_cargo_hack_cannot_run_against_the_callers_manifests() {
    let step = Step::command(
        "fixture.hack",
        "unsafe source",
        "cargo",
        vec!["hack", "check", "--no-dev-deps"],
    );
    assert!(step
        .configuration_error()
        .unwrap()
        .contains("disposable source"));
    let step = step.in_disposable_source();
    assert!(step
        .configuration_error()
        .unwrap()
        .contains("exclusive feature-coverage resource"));
}

#[test]
fn command_listing_cannot_qualify_as_a_compile() {
    let mut step = generate_steps(&inventory()).unwrap().remove(0);
    step.args.push("--print-command-list");
    assert!(step
        .configuration_error()
        .unwrap()
        .contains("cannot qualify"));
}
