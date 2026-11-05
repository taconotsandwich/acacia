use super::*;

fn row(package: &'static str, rationale: &'static str) -> ExclusionRow {
    ExclusionRow {
        package,
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale,
    }
}

fn target() -> InventoryTarget {
    InventoryTarget {
        name: "build-script-build".to_owned(),
        target_kind: "custom-build".to_owned(),
        kind: InventoryKind::CustomBuild,
        required_features: BTreeSet::new(),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        tested_by_default: false,
        benched_by_default: false,
        uses_libtest_harness: false,
        doctest: false,
    }
}

fn target_map(packages: &[&str]) -> CargoInventory {
    CargoInventory {
        packages: packages
            .iter()
            .map(|package| {
                (
                    (*package).to_owned(),
                    InventoryPackage {
                        features: BTreeMap::new(),
                        dependency_features: BTreeMap::new(),
                        dependency_available_features: BTreeMap::new(),
                        targets: vec![target()],
                    },
                )
            })
            .collect(),
    }
}

#[test]
fn duplicate_and_unsorted_exclusion_rows_fail_closed() {
    let targets = target_map(&["fixture-a", "fixture-b"]);
    let a = row(
        "fixture-a",
        "fixture-a build script has no independent target selector.",
    );
    let b = row(
        "fixture-b",
        "fixture-b build script has no independent target selector.",
    );
    assert!(
        build_exclusions(&[a, a], &targets)
            .unwrap_err()
            .contains("strictly sorted and unique")
    );
    assert!(
        build_exclusions(&[b, a], &targets)
            .unwrap_err()
            .contains("strictly sorted and unique")
    );
}

#[test]
fn stale_and_new_live_custom_build_targets_fail_closed() {
    let stale = row(
        "fixture-stale",
        "fixture-stale build script has no independent target selector.",
    );
    assert!(
        build_exclusions(&[stale], &target_map(&["fixture-live"]))
            .unwrap_err()
            .contains("stale target")
    );

    let live = row(
        "fixture-live",
        "fixture-live build script has no independent target selector.",
    );
    let error =
        build_exclusions(&[live], &target_map(&["fixture-live", "fixture-new"])).unwrap_err();
    assert!(error.contains("missing="), "{error}");
    assert!(error.contains("fixture-new"), "{error}");
}

#[test]
fn vague_or_cross_subject_rationales_fail_closed() {
    let targets = target_map(&["fixture"]);
    for invalid in [
        row("fixture", "excluded"),
        row(
            "fixture",
            "other-package build script has no independent target selector.",
        ),
        row(
            "fixture",
            " fixture build script has no independent target selector.",
        ),
    ] {
        let error = build_exclusions(&[invalid], &targets).unwrap_err();
        assert!(error.contains("subject-specific rationale"), "{error}");
    }
}
