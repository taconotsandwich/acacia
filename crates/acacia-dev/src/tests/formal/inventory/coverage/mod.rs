use crate::cargo_inventory::InventoryPackage;
use crate::verify::LibtestSelection;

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
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness,
        doctest,
    }
}

fn fixture_inventory(doctest: bool) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: BTreeMap::new(),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets: vec![target(InventoryKind::Library, doctest)],
            },
        )]),
    }
}

fn subjects_for_suite(
    suite_target: CargoTestTarget,
    targets: &CargoInventory,
) -> BTreeSet<WorkspaceSubject> {
    let target = LibtestTarget {
        runner: crate::verify::LibtestRunner::Cargo,
        packages: vec!["fixture"],
        selection: LibtestSelection::new(None, false, false),
        required_suites: vec![LibtestSuite::new("fixture", suite_target)],
    };
    let step = Step::command(
        "fixture.coverage",
        "fixture coverage",
        "cargo",
        vec!["test", "-p", "fixture"],
    );
    let mut subjects = BTreeSet::new();
    collect_libtest_subjects(&target, &step, targets, &mut subjects).unwrap();
    subjects
}

#[test]
fn unit_library_coverage_cannot_satisfy_doctest_coverage() {
    let targets = fixture_inventory(true);
    let library = target_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap();
    let doctest = doctest_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap();
    assert_ne!(library, doctest);
    let package = WorkspaceSubject::crate_package("fixture").unwrap();

    let library_subjects = subjects_for_suite(CargoTestTarget::Lib, &targets);
    assert_eq!(
        library_subjects,
        BTreeSet::from([package.clone(), library.clone()])
    );

    let doctest_subjects = subjects_for_suite(CargoTestTarget::DocTests("fixture"), &targets);
    assert_eq!(doctest_subjects, BTreeSet::from([package, doctest]));
}

#[test]
fn doctest_coverage_rejects_a_library_with_doctests_disabled() {
    let targets = fixture_inventory(false);
    let suite = LibtestSuite::new("fixture", CargoTestTarget::DocTests("fixture"));
    let error = exact_suite_target(&suite, &targets).unwrap_err();
    assert!(error.contains("doctests disabled"), "{error}");
}

#[test]
fn libtest_coverage_cannot_relabel_a_custom_harness() {
    let targets = CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: BTreeMap::new(),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets: vec![target(InventoryKind::CustomHarness, false)],
            },
        )]),
    };
    let suite = LibtestSuite::new("fixture", CargoTestTarget::IntegrationTest("fixture"));
    let error = exact_suite_target(&suite, &targets).unwrap_err();
    assert!(error.contains("0 Cargo targets"), "{error}");
}

#[test]
fn coverage_attribution_rejects_workspace_and_source_substitution() {
    for args in [
        vec!["test", "-p", "fixture", "--exclude", "other"],
        vec![
            "test",
            "-p",
            "fixture",
            "--manifest-path",
            "other/Cargo.toml",
        ],
    ] {
        let step = Step::command("fixture.coverage", "fixture coverage", "cargo", args);
        assert!(exact_required_package(&step).is_err());
    }
}

#[test]
fn custom_harness_coverage_uses_the_custom_argument_dialect() {
    let targets = CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: BTreeMap::new(),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets: vec![target(InventoryKind::CustomHarness, false)],
            },
        )]),
    };
    let step = Step::command(
        "fixture.custom",
        "fixture custom harness",
        "cargo",
        vec![
            "test", "-p", "fixture", "--test", "fixture", "--", "--tags", "@smoke",
        ],
    );
    let mut subjects = BTreeSet::new();

    collect_custom_harness_subjects(&step, &targets, &mut subjects).unwrap();

    assert_eq!(
        subjects,
        BTreeSet::from([
            WorkspaceSubject::crate_package("fixture").unwrap(),
            target_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap(),
        ])
    );
}
