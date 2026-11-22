use acacia_dev_catalog::cargo_inventory::{InventoryKind, InventoryPackage, InventoryTarget};
use acacia_dev_catalog::{step_catalog::cargo_tests, test_support::catalog_step};

use super::*;

fn target(kind: InventoryKind, doctest: bool) -> InventoryTarget {
    let uses_libtest_harness = !matches!(
        &kind,
        InventoryKind::CustomHarness | InventoryKind::CustomBuild | InventoryKind::Unsupported(_)
    );
    let target_kind = match &kind {
        InventoryKind::Library => "lib",
        InventoryKind::CustomHarness | InventoryKind::IntegrationTest => "test",
        InventoryKind::Binary => "bin",
        InventoryKind::Example => "example",
        InventoryKind::Bench => "bench",
        InventoryKind::CustomBuild => "custom-build",
        InventoryKind::Unsupported(_) => "unsupported",
    };
    InventoryTarget {
        name: "fixture".to_owned(),
        target_kind: target_kind.to_owned(),
        kind,
        required_features: BTreeSet::new(),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness,
        doctest,
    }
}

/// The `fixture` package with this one target.
fn fixture_inventory(target: InventoryTarget) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: BTreeMap::new(),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets: vec![target],
            },
        )]),
    }
}

/// The subjects a libtest step running `target` of `fixture` covers.
fn subjects_for_target(
    target: ExecutingTarget,
    targets: &CargoInventory,
) -> Result<BTreeSet<WorkspaceSubject>, String> {
    let test = CargoTest {
        package: "fixture".to_owned(),
        custom: false,
        targets: BTreeSet::from([target]),
        test_groups: BTreeSet::new(),
    };
    test_subjects("fixture.coverage", &test, targets)
}

#[test]
fn unit_library_coverage_cannot_satisfy_doctest_coverage() {
    let targets = fixture_inventory(target(InventoryKind::Library, true));
    let library = target_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap();
    let doctest = doctest_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap();
    assert_ne!(library, doctest);
    let package = WorkspaceSubject::crate_package("fixture").unwrap();

    let library_subjects = subjects_for_target(ExecutingTarget::Library, &targets).unwrap();
    assert_eq!(
        library_subjects,
        BTreeSet::from([package.clone(), library.clone()])
    );

    let doctest_subjects =
        subjects_for_target(ExecutingTarget::DocTests("fixture".to_owned()), &targets).unwrap();
    assert_eq!(doctest_subjects, BTreeSet::from([package, doctest]));
}

#[test]
fn doctest_coverage_rejects_a_library_with_doctests_disabled() {
    let targets = fixture_inventory(target(InventoryKind::Library, false));
    let error =
        subjects_for_target(ExecutingTarget::DocTests("fixture".to_owned()), &targets).unwrap_err();
    assert!(error.contains("doctest-enabled library"), "{error}");
}

#[test]
fn libtest_coverage_cannot_relabel_a_custom_harness() {
    let targets = fixture_inventory(target(InventoryKind::CustomHarness, false));
    let error = subjects_for_target(
        ExecutingTarget::IntegrationTest("fixture".to_owned()),
        &targets,
    )
    .unwrap_err();
    assert!(error.contains("0 Cargo targets"), "{error}");
}

#[test]
fn custom_harness_coverage_uses_the_custom_argument_dialect() {
    let targets = fixture_inventory(target(InventoryKind::CustomHarness, false));
    let steps = [catalog_step(
        "fixture.custom",
        None,
        &[
            "cargo", "test", "-p", "fixture", "--test", "fixture", "--", "--tags", "@smoke",
        ],
    )];
    let tests = cargo_tests(&targets, &steps).unwrap();

    assert_eq!(
        test_subjects("fixture.custom", &tests["fixture.custom"], &targets).unwrap(),
        BTreeSet::from([
            WorkspaceSubject::crate_package("fixture").unwrap(),
            target_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap(),
        ])
    );
}

#[test]
fn packaged_video_coverage_requires_the_shared_integration_module() {
    let mut suite = target(InventoryKind::IntegrationTest, false);
    suite.name = "integration".to_owned();
    let mut example = target(InventoryKind::Example, false);
    example.name = "video-packaged".to_owned();
    let mut package = fixture_inventory(suite.clone())
        .packages
        .remove("fixture")
        .unwrap();
    package.targets.push(example.clone());
    let inventory = CargoInventory {
        packages: BTreeMap::from([("acacia-test-runner".to_owned(), package)]),
    };
    let mut test = CargoTest {
        package: "acacia-test-runner".to_owned(),
        custom: false,
        targets: BTreeSet::from([ExecutingTarget::IntegrationTest("integration".to_owned())]),
        test_groups: BTreeSet::new(),
    };
    assert!(
        test_subjects("video.packaged-contract", &test, &inventory)
            .unwrap_err()
            .contains("video_project")
    );
    test.test_groups.insert((
        "integration".to_owned(),
        Some("video_project".to_owned()),
        None,
    ));
    let subjects = test_subjects("video.packaged-contract", &test, &inventory).unwrap();
    assert!(subjects.contains(&target_subject("acacia-test-runner", &example).unwrap()));
    assert!(subjects.contains(&target_subject("acacia-test-runner", &suite).unwrap()));
    let other = test_subjects("fixture.other-step", &test, &inventory).unwrap();
    assert!(!other.contains(&target_subject("acacia-test-runner", &example).unwrap()));
}
