
use acacia_validation::{CompletenessFinding, CompletenessRatchet, CompletenessSubject};

use super::*;
use crate::verify::{
    CargoTestTarget, EvidencePolicy, InventoryPackage, LibtestSelection, LibtestSuite,
};

fn live_catalog_digest() -> EvidenceDigest {
    crate::formal::live_catalog().unwrap().digest().unwrap()
}

#[test]
fn live_doctest_subjects_match_doctest_enabled_cargo_libraries() {
    let targets = CargoInventory::workspace(&crate::workspace_root().unwrap()).unwrap();
    let expected = targets
        .packages
        .iter()
        .flat_map(|(package, inventory)| {
            inventory
                .targets
                .iter()
                .filter(|target| target.kind == InventoryKind::Library && target.doctest)
                .map(|target| doctest_subject(package, target).unwrap())
        })
        .collect::<BTreeSet<_>>();
    assert!(!expected.is_empty());

    let actual = live_completeness_inventory()
        .unwrap()
        .workspace_subjects()
        .iter()
        .filter(|subject| subject.target_class() == Some("doctest"))
        .cloned()
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected);
    assert!(actual.iter().all(|subject| {
        subject.target_kind() == Some("doc")
            && subject.target_name().is_some()
            && targets.packages[subject.package()]
                .targets
                .iter()
                .any(|target| {
                    target.kind == InventoryKind::Library
                        && target.doctest
                        && Some(target.name.as_str()) == subject.target_name()
                })
    }));
}

#[test]
fn live_inventory_contains_exact_custom_and_standard_harness_classes() {
    let targets = CargoInventory::workspace(&crate::workspace_root().unwrap()).unwrap();
    let acceptance = targets.packages["acacia-acceptance"]
        .targets
        .iter()
        .find(|target| target.name == "acceptance")
        .unwrap();
    assert_eq!(acceptance.kind, InventoryKind::CustomHarness);

    let ordinary = targets.packages["acacia-import-cli"]
        .targets
        .iter()
        .find(|target| target.name == "import_model")
        .unwrap();
    assert_eq!(ordinary.kind, InventoryKind::IntegrationTest);
}

#[test]
fn standalone_inventory_rejects_a_gated_suite_without_its_required_feature() {
    let targets = CargoInventory {
        packages: std::collections::BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: std::collections::BTreeMap::from([("gated".to_owned(), Vec::new())]),
                dependency_features: std::collections::BTreeMap::new(),
                dependency_available_features: std::collections::BTreeMap::new(),
                targets: vec![InventoryTarget {
                    name: "gated_test".to_owned(),
                    target_kind: "test".to_owned(),
                    kind: InventoryKind::IntegrationTest,
                    required_features: BTreeSet::from(["gated".to_owned()]),
                    source_feature_gate: None,
                    tested_by_default: true,
                    benched_by_default: false,
                    uses_libtest_harness: true,
                    doctest: false,
                }],
            },
        )]),
    };
    let step = Step::command(
        "fixture.gated",
        "fixture gated target",
        "cargo",
        vec!["test", "-p", "fixture", "--test", "gated_test"],
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "fixture",
            CargoTestTarget::IntegrationTest("gated_test"),
            vec!["sentinel"],
        )],
    ));

    let projection = crate::formal::live_projection().unwrap();
    let error =
        build_inventory(&targets, &projection, &live_catalog_digest(), &[step]).unwrap_err();
    assert!(error.contains("requires features"), "{error}");

    let maintenance = Step::command(
        "fixture.invalid-maintenance",
        "fixture invalid maintenance coverage",
        "cargo",
        vec![
            "check",
            "-p",
            "fixture",
            "--features",
            "gated",
            "--test",
            "gated_test",
        ],
    );
    let error = build_inventory(
        &targets,
        &projection,
        &live_catalog_digest(),
        &[maintenance],
    )
    .unwrap_err();
    assert!(error.contains("invalid configuration"), "{error}");
    assert!(error.contains("explicit evidence policy"), "{error}");
}

#[test]
fn standalone_inventory_rejects_nonexecuting_test_evidence() {
    let targets = CargoInventory {
        packages: std::collections::BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: std::collections::BTreeMap::new(),
                dependency_features: std::collections::BTreeMap::new(),
                dependency_available_features: std::collections::BTreeMap::new(),
                targets: vec![InventoryTarget {
                    name: "fixture".to_owned(),
                    target_kind: "lib".to_owned(),
                    kind: InventoryKind::Library,
                    required_features: BTreeSet::new(),
                    source_feature_gate: None,
                    tested_by_default: true,
                    benched_by_default: true,
                    uses_libtest_harness: true,
                    doctest: true,
                }],
            },
        )]),
    };
    let step = Step::command(
        "fixture.no-run",
        "fixture compile-only test",
        "cargo",
        vec!["test", "-p", "fixture", "--lib", "--no-run"],
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "fixture",
            CargoTestTarget::Lib,
            vec!["sentinel"],
        )],
    ));

    let projection = crate::formal::live_projection().unwrap();
    let error =
        build_inventory(&targets, &projection, &live_catalog_digest(), &[step]).unwrap_err();
    assert!(error.contains("invalid configuration"), "{error}");
    assert!(error.contains("compile-only"), "{error}");
}

#[test]
fn live_report_does_not_call_exactly_excluded_custom_build_targets_unmapped() {
    let catalog = crate::formal::live_catalog().unwrap();
    let inventory = live_completeness_inventory().unwrap();
    let custom_build_subjects = inventory
        .workspace_subjects()
        .iter()
        .filter(|subject| subject.target_class() == Some("custom-build"))
        .cloned()
        .collect::<BTreeSet<_>>();
    assert!(!custom_build_subjects.is_empty());
    let excluded_custom_build_subjects = inventory
        .exclusions()
        .iter()
        .filter_map(|exclusion| match exclusion.subject() {
            CompletenessSubject::Workspace(subject)
                if subject.target_class() == Some("custom-build") =>
            {
                Some(subject.clone())
            }
            CompletenessSubject::Workspace(_) | CompletenessSubject::Configuration(_) => None,
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(excluded_custom_build_subjects, custom_build_subjects);

    let report = CompletenessRatchet::diagnose(&catalog, &inventory);
    for finding in report.findings() {
        if let CompletenessFinding::UnmappedWorkspaceSubject { subject } = finding {
            assert_ne!(
                subject.target_class(),
                Some("custom-build"),
                "exactly excluded custom-build target remained unmapped: {subject}"
            );
        }
    }
}
