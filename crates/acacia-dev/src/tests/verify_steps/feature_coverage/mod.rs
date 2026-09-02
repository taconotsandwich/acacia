use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::verify::{HostPlatform, InventoryPackage, StepKind, StepResource};

fn inventory() -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([
            (
                "featureful".to_owned(),
                InventoryPackage {
                    features: BTreeMap::from([
                        ("default".to_owned(), vec!["std".to_owned()]),
                        ("parallel".to_owned(), vec!["std".to_owned()]),
                        ("std".to_owned(), Vec::new()),
                    ]),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: Vec::new(),
                },
            ),
            (
                "featureless".to_owned(),
                InventoryPackage {
                    features: BTreeMap::new(),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: Vec::new(),
                },
            ),
        ]),
    }
}

#[test]
fn matrix_covers_featureless_and_each_declared_feature_once() {
    let steps = generate_steps(&inventory());

    assert_eq!(steps.len(), 4);
    assert_eq!(
        steps
            .iter()
            .map(|step| step.id.as_str())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "feature-coverage.featureful.feature.default",
            "feature-coverage.featureful.feature.parallel",
            "feature-coverage.featureful.feature.std",
            "feature-coverage.featureful.none",
        ])
    );
    assert!(steps.iter().all(|step| {
        step.args.contains(&"--no-default-features")
            && step.args.contains(&"--all-targets")
            && step.args.contains(&"--locked")
            && !step.args.contains(&"--all-features")
            && matches!(&step.evidence_policy, EvidencePolicy::CompileOnly)
            && step.scheduling_resources() == vec![StepResource::FeatureCoverage]
    }));
}

#[test]
fn each_feature_entry_selects_only_that_feature() {
    let steps = generate_steps(&inventory());
    let selections = steps
        .iter()
        .filter_map(|step| {
            step.args
                .windows(2)
                .find(|pair| pair[0] == "--features")
                .map(|pair| pair[1])
        })
        .collect::<BTreeSet<_>>();

    assert_eq!(selections, BTreeSet::from(["default", "parallel", "std"]));
    assert!(selections.iter().all(|feature| !feature.contains(',')));
}

#[test]
fn editor_closure_checks_require_a_unix_desktop_host() {
    let unix_desktop = StepKind::HostRequired(HostPlatform::UnixDesktop);
    assert_eq!(feature_step("acacia-editor", None).kind, unix_desktop);
    assert_eq!(
        feature_step("acacia-editor-shell", Some("default")).kind,
        unix_desktop
    );
    assert_eq!(
        feature_step("acacia-cli", Some("editor")).kind,
        unix_desktop
    );
    assert_eq!(feature_step("acacia-cli", Some("full")).kind, unix_desktop);
    assert_eq!(
        feature_step("acacia-cli", Some("import")).kind,
        StepKind::Command
    );
    assert_eq!(feature_step("acacia-cli", None).kind, StepKind::Command);
    assert_eq!(
        feature_step("acacia-core", Some("std")).kind,
        StepKind::Command
    );
}

#[test]
fn step_fragments_encode_non_identifier_bytes_without_collisions() {
    assert_eq!(step_fragment("render/path"), "render_2fpath");
    assert_eq!(step_fragment("render_2fpath"), "render_5f2fpath");
}
