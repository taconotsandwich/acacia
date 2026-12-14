use acacia_validation::{CompletenessFinding, CompletenessRatchet, CompletenessSubject};

use super::*;
use acacia_dev_catalog::test_support::{catalog_step, fixture_inventory, fixture_test};

fn live_catalog_digest() -> EvidenceDigest {
    crate::formal::live_catalog().unwrap().digest().unwrap()
}

#[test]
fn live_doctest_subjects_match_doctest_enabled_cargo_libraries() {
    let targets = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap()).unwrap();
    let expected = targets
        .packages
        .iter()
        .filter(|(package, _)| {
            !acacia_dev_catalog::rows::EXCLUDED_PACKAGES
                .iter()
                .any(|(excluded, _)| *excluded == package.as_str())
        })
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
            && targets.packages[subject.package()].targets.iter().any(|target| {
                target.kind == InventoryKind::Library
                    && target.doctest
                    && Some(target.name.as_str()) == subject.target_name()
            })
    }));
}

#[test]
fn live_inventory_contains_exact_custom_and_standard_harness_classes() {
    let targets = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap()).unwrap();
    let custom_harness = targets.packages["acacia-winit"]
        .targets
        .iter()
        .find(|target| target.name == "native_lifecycle")
        .unwrap();
    assert_eq!(custom_harness.kind, InventoryKind::CustomHarness);

    let ordinary = targets.packages["acacia-import-cli"]
        .targets
        .iter()
        .find(|target| target.name == "integration")
        .unwrap();
    assert_eq!(ordinary.kind, InventoryKind::IntegrationTest);
}

#[test]
fn standalone_inventory_rejects_a_gated_suite_without_its_required_feature() {
    let targets = fixture_inventory(vec![fixture_test("gated_test", false)]);
    let step = catalog_step(
        "fixture.gated",
        Some("libtest"),
        &["cargo", "test", "-p", "fixture", "--test", "gated_test"],
    );

    let projection = crate::formal::live_projection().unwrap();
    let error = build_inventory(&targets, &projection, &live_catalog_digest(), &[step]).unwrap_err();
    assert!(error.contains("requires features"), "{error}");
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
            CompletenessSubject::Workspace(subject) if subject.target_class() == Some("custom-build") => {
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
