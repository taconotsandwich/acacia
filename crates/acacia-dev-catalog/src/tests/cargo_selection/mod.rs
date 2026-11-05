use std::collections::BTreeMap;

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TargetSelectionStatus {
    NotSelected,
    Selected,
    Unsupported,
}

fn target_selection_status(
    selector: &CargoTargetSelector<'_>,
    target: &InventoryTarget,
) -> TargetSelectionStatus {
    match resolved_target(selector, target) {
        ResolvedTargetSelection::NotSelected => TargetSelectionStatus::NotSelected,
        ResolvedTargetSelection::Selected(_) => TargetSelectionStatus::Selected,
        ResolvedTargetSelection::Unsupported(_) => TargetSelectionStatus::Unsupported,
    }
}

#[test]
fn cargo_selection_fails_closed_on_unparsed_options() {
    let error = command_selection(&[
        "test",
        "-p",
        "fixture",
        "--future-target-selector",
        "gated_test",
    ])
    .expect_err("unknown Cargo selector must fail closed");
    assert!(error.contains("unparsed Cargo option"));
}

fn selection_target(
    kind: InventoryKind,
    tested_by_default: bool,
    benched_by_default: bool,
) -> InventoryTarget {
    let target_kind = match &kind {
        InventoryKind::Library => "lib",
        InventoryKind::Binary => "bin",
        InventoryKind::IntegrationTest | InventoryKind::CustomHarness => "test",
        InventoryKind::Example => "example",
        InventoryKind::Bench => "bench",
        InventoryKind::CustomBuild => "custom-build",
        InventoryKind::Unsupported(_) => "future-target",
    };
    let uses_libtest_harness = !matches!(
        &kind,
        InventoryKind::CustomHarness | InventoryKind::CustomBuild | InventoryKind::Unsupported(_)
    );
    InventoryTarget {
        name: "selected".to_owned(),
        target_kind: target_kind.to_owned(),
        kind,
        required_features: BTreeSet::new(),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        tested_by_default,
        benched_by_default,
        uses_libtest_harness,
        doctest: false,
    }
}

#[test]
fn broad_benches_follow_the_manifest_bit_for_every_supported_target_kind() {
    for kind in [
        InventoryKind::Library,
        InventoryKind::Binary,
        InventoryKind::IntegrationTest,
        InventoryKind::CustomHarness,
        InventoryKind::Example,
        InventoryKind::Bench,
    ] {
        let selected = selection_target(kind.clone(), false, true);
        assert_eq!(
            target_selection_status(&CargoTargetSelector::Benches, &selected),
            TargetSelectionStatus::Selected,
            "{kind:?} with bench=true must be selected"
        );
        assert!(target_selected_by(&CargoTargetSelector::Benches, &selected));

        let omitted = selection_target(kind.clone(), false, false);
        assert_eq!(
            target_selection_status(&CargoTargetSelector::Benches, &omitted),
            TargetSelectionStatus::NotSelected,
            "{kind:?} with bench=false must not be selected"
        );
        assert!(!target_selected_by(&CargoTargetSelector::Benches, &omitted));
    }

    let custom_build = selection_target(InventoryKind::CustomBuild, false, true);
    assert_eq!(
        target_selection_status(&CargoTargetSelector::Benches, &custom_build),
        TargetSelectionStatus::NotSelected
    );
}

#[test]
fn named_bench_selection_ignores_the_broad_bench_default_bit() {
    let benchmark = selection_target(InventoryKind::Bench, false, false);
    assert!(target_selected_by(
        &CargoTargetSelector::Bench("selected"),
        &benchmark
    ));
    assert!(!target_selected_by(
        &CargoTargetSelector::Benches,
        &benchmark
    ));

    let binary = selection_target(InventoryKind::Binary, false, true);
    assert!(!target_selected_by(
        &CargoTargetSelector::Bench("selected"),
        &binary
    ));
}

#[test]
fn default_test_selection_includes_test_enabled_examples_and_benchmarks() {
    let package = InventoryPackage {
        features: BTreeMap::new(),
        dependency_features: BTreeMap::new(),
        dependency_available_features: BTreeMap::new(),
        targets: vec![
            selection_target(InventoryKind::Example, true, false),
            selection_target(InventoryKind::Bench, true, true),
        ],
    };
    let selected = default_executing_targets(&package, &BTreeSet::new(), false);
    assert!(selected.contains(&ExecutingTarget::Example("selected".to_owned())));
    assert!(selected.contains(&ExecutingTarget::Bench("selected".to_owned())));

    let disabled = InventoryPackage {
        targets: vec![
            selection_target(InventoryKind::Example, false, true),
            selection_target(InventoryKind::Bench, false, true),
        ],
        ..package
    };
    assert!(default_executing_targets(&disabled, &BTreeSet::new(), false).is_empty());
}

#[test]
fn default_doctests_depend_only_on_a_cargo_side_testname() {
    let mut library = selection_target(InventoryKind::Library, true, true);
    library.doctest = true;
    let package = InventoryPackage {
        features: BTreeMap::new(),
        dependency_features: BTreeMap::new(),
        dependency_available_features: BTreeMap::new(),
        targets: vec![library],
    };

    let without_cargo_testname = default_executing_targets(&package, &BTreeSet::new(), true);
    assert!(without_cargo_testname.contains(&ExecutingTarget::Library));
    assert!(without_cargo_testname.contains(&ExecutingTarget::DocTests("selected".to_owned())));

    let with_cargo_testname = default_executing_targets(&package, &BTreeSet::new(), false);
    assert!(with_cargo_testname.contains(&ExecutingTarget::Library));
    assert!(!with_cargo_testname.contains(&ExecutingTarget::DocTests("selected".to_owned())));
}

#[test]
fn unsupported_broad_selection_is_reported_but_never_attributed_as_reachable() {
    let unsupported = selection_target(
        InventoryKind::Unsupported("future-target".to_owned()),
        true,
        true,
    );
    for selector in [
        CargoTargetSelector::Tests,
        CargoTargetSelector::Benches,
        CargoTargetSelector::AllTargets,
    ] {
        assert_eq!(
            target_selection_status(&selector, &unsupported),
            TargetSelectionStatus::Unsupported
        );
        assert!(
            !target_selected_by(&selector, &unsupported),
            "formal reachability must fail closed for {selector:?}"
        );
    }

    let package = InventoryPackage {
        features: BTreeMap::new(),
        dependency_features: BTreeMap::new(),
        dependency_available_features: BTreeMap::new(),
        targets: vec![unsupported],
    };
    let selection = CargoCommandSelection {
        targets: vec![CargoTargetSelector::AllTargets],
        ..CargoCommandSelection::default()
    };
    assert!(explicitly_selected_targets(&package, &BTreeSet::new(), &selection).is_empty());
}

#[test]
fn dependency_scoped_cli_features_require_an_exact_workspace_feature() {
    let package = InventoryPackage {
        features: BTreeMap::from([
            ("default".to_owned(), Vec::new()),
            ("gated".to_owned(), Vec::new()),
            (
                "optional-dep".to_owned(),
                vec!["dep:optional-dep".to_owned()],
            ),
        ]),
        dependency_features: BTreeMap::from([
            ("external".to_owned(), true),
            ("optional-dep".to_owned(), true),
        ]),
        dependency_available_features: BTreeMap::from([(
            "optional-dep".to_owned(),
            BTreeSet::from(["authoring".to_owned(), "serde".to_owned()]),
        )]),
        targets: Vec::new(),
    };
    for all_features in [false, true] {
        let selection = CargoCommandSelection {
            features: vec!["optional-dep/serde"],
            all_features,
            ..CargoCommandSelection::default()
        };
        let enabled = enabled_features("fixture", &package, &selection).unwrap();
        assert!(enabled.contains("optional-dep"));
    }

    for all_features in [false, true] {
        for feature in ["optional-dep/missing", "external/serde"] {
            let selection = CargoCommandSelection {
                features: vec![feature],
                all_features,
                ..CargoCommandSelection::default()
            };
            assert!(enabled_features("fixture", &package, &selection).is_err());
        }
    }

    let package_local = CargoCommandSelection {
        features: vec!["fixture/gated"],
        ..CargoCommandSelection::default()
    };
    assert!(
        enabled_features("fixture", &package, &package_local)
            .unwrap()
            .contains("gated")
    );
}

#[test]
fn a_custom_harness_is_selected_by_its_exact_test_target() {
    let mut custom = selection_target(InventoryKind::CustomHarness, false, false);
    custom.name = "acceptance".to_owned();
    let inventory = CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_owned(),
            InventoryPackage {
                features: BTreeMap::new(),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets: vec![
                    custom,
                    selection_target(InventoryKind::IntegrationTest, true, false),
                ],
            },
        )]),
    };
    let custom_args = [
        "test",
        "-p",
        "fixture",
        "--test",
        "acceptance",
        "--",
        "--only",
        "x",
    ];
    assert!(selects_custom_harness(&inventory, &custom_args));
    for args in [
        &["test", "-p", "fixture", "--test", "selected"][..],
        &["test", "-p", "fixture"],
        &["test", "-p", "fixture", "--all-targets"],
        &["test", "-p", "other", "--test", "acceptance"],
        &[
            "test",
            "-p",
            "fixture",
            "-p",
            "other",
            "--test",
            "acceptance",
        ],
    ] {
        assert!(!selects_custom_harness(&inventory, args), "{args:?}");
    }
}

/// An integration target with the feature-gated module `gated` holding
/// `tests`, and the other tests `ungated`.
fn grouped_target(tests: Vec<ModuleTest>, ungated: Vec<ModuleTest>) -> InventoryTarget {
    let mut target = selection_target(InventoryKind::IntegrationTest, true, false);
    target.module_feature_gates = BTreeMap::from([(
        "gated".to_owned(),
        GatedModule {
            predicate: FeaturePredicate::Feature("mesh".to_owned()),
            tests,
        },
    )]);
    target.ungated_tests = ungated;
    target
}

fn module_test(name: &str, gate: Option<&str>, ignored: bool) -> ModuleTest {
    ModuleTest {
        name: name.to_owned(),
        gate: gate.map(|feature| FeaturePredicate::Feature(feature.to_owned())),
        ignored,
    }
}

#[test]
fn a_gated_module_is_reached_only_through_a_test_the_step_runs() {
    let target = grouped_target(
        vec![
            module_test("gated::plain", None, false),
            module_test("gated::slow", None, true),
            module_test("gated::obj_only", Some("obj"), false),
        ],
        Vec::new(),
    );
    let groups = test_groups(&target);
    let group = groups.iter().find(|group| group.gate.is_none()).unwrap();
    let enabled = BTreeSet::from(["mesh".to_owned()]);
    for (args, reached) in [
        (&["test"][..], true),
        (&["test", "gated::plain"], true),
        (&["test", "--", "--exact", "gated::plain"], true),
        (&["test", "--", "--exact", "gated::"], false),
        (&["test", "--", "--exact", "gated::slow"], false),
        (&["test", "--", "--ignored"], true),
        (&["test", "--", "--ignored", "gated::plain"], false),
        (
            &["test", "--", "--include-ignored", "--exact", "gated::slow"],
            true,
        ),
        (&["test", "--", "obj_only"], false),
        (&["test", "--", "gated", "--skip", "plain"], false),
        (&["test", "--", "--exact", "--skip", "gated::"], true),
        (&["test", "--", "other"], false),
    ] {
        let selection = command_selection(args).unwrap();
        assert_eq!(group.runs(&selection, &enabled), reached, "{args:?}");
    }
    let selection = command_selection(&["test"]).unwrap();
    assert!(!group.runs(&selection, &BTreeSet::new()));
}

#[test]
fn each_gate_of_a_targets_tests_is_a_group_of_its_own() {
    let target = grouped_target(
        vec![
            module_test("gated::plain", None, false),
            module_test("gated::obj_only", Some("obj"), false),
            module_test("gated::obj_too", Some("obj"), false),
        ],
        vec![
            module_test("root_plain", None, false),
            module_test("root_obj", Some("obj"), false),
        ],
    );
    let groups = test_groups(&target);
    let key = |module: Option<&str>, gate: Option<&str>| {
        (module.map(str::to_owned), gate.map(str::to_owned))
    };
    let plain = key(Some("gated"), None);
    let obj = key(Some("gated"), Some("+obj"));
    let root_obj = key(None, Some("+obj"));
    assert_eq!(
        groups.iter().map(TestGroup::key).collect::<Vec<_>>(),
        [plain.clone(), obj.clone(), root_obj.clone()]
    );
    let mesh = BTreeSet::from(["mesh".to_owned()]);
    let both = BTreeSet::from(["mesh".to_owned(), "obj".to_owned()]);
    let obj_only = BTreeSet::from(["obj".to_owned()]);
    for (args, enabled, group, reached) in [
        (&["test"][..], &mesh, &obj, false),
        (&["test"], &both, &obj, true),
        (&["test"], &both, &plain, true),
        (&["test"], &obj_only, &obj, false),
        (&["test", "--", "plain"], &both, &obj, false),
        (&["test", "--", "obj_too"], &both, &obj, true),
        (&["test", "--", "obj_too"], &both, &plain, false),
        (&["test"], &mesh, &root_obj, false),
        (&["test"], &obj_only, &root_obj, true),
        (&["test", "--", "gated::"], &both, &root_obj, false),
        (&["test", "--", "root_obj"], &obj_only, &root_obj, true),
    ] {
        let selection = command_selection(args).unwrap();
        let runs = groups
            .iter()
            .find(|candidate| candidate.key() == *group)
            .unwrap()
            .runs(&selection, enabled);
        assert_eq!(runs, reached, "{args:?} {enabled:?} {group:?}");
    }
}
