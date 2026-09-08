use super::*;
use crate::verify::evidence::{LibtestSelection, LibtestSuite};

#[path = "explicit_selection.rs"]
mod explicit_selection;

fn fixture_inventory(targets: Vec<InventoryTarget>) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_string(),
            InventoryPackage {
                features: BTreeMap::from([("gated".to_string(), Vec::new())]),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets,
            },
        )]),
    }
}

fn fixture_test(name: &str, custom: bool) -> InventoryTarget {
    InventoryTarget {
        name: name.to_string(),
        target_kind: "test".to_owned(),
        kind: if custom {
            InventoryKind::CustomHarness
        } else {
            InventoryKind::IntegrationTest
        },
        required_features: BTreeSet::from(["gated".to_string()]),
        source_feature_gate: None,
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness: !custom,
        doctest: false,
    }
}

fn libtest_fixture_step(args: Vec<&'static str>, target: &'static str, package_wide: bool) -> Step {
    Step::command("fixture.step", "fixture", "cargo", args).with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false).with_package_wide(package_wide),
        vec![LibtestSuite::new(
            "fixture",
            CargoTestTarget::IntegrationTest(target),
        )],
    ))
}

#[test]
fn verifier_cargo_targets_match_workspace_metadata() {
    let root = crate::workspace_root().expect("workspace root");
    let inventory = CargoInventory::workspace(&root).expect("workspace Cargo target inventory");
    let steps = all_steps();
    let omissions = omissions::target_omissions(&inventory, &steps);
    assert!(
        omissions.windows(2).all(|pair| pair[0] < pair[1]),
        "global Cargo target omissions must be sorted and unique: {omissions:?}"
    );
    let deferral_errors = omissions::validate_deferred_target_ledger(&inventory, &steps);
    assert!(
        deferral_errors.is_empty(),
        "deferred Cargo target ledger mismatches:\n{}",
        deferral_errors.join("\n")
    );
    inventory
        .validate_test_catalog(&steps)
        .expect("already-loaded Cargo inventory validates the complete catalog");
    let errors = validate_catalog(&inventory, &steps);
    assert!(
        errors.is_empty(),
        "verifier Cargo target inventory mismatches:\n{}",
        errors.join("\n")
    );
}

#[test]
fn inventory_rejects_missing_required_features() {
    let inventory = fixture_inventory(vec![fixture_test("gated_test", false)]);
    let step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--test", "gated_test"],
        "gated_test",
        false,
    );
    let errors = validate_catalog(&inventory, &[step]);
    assert!(errors
        .iter()
        .any(|error| error.contains("requires features")));
}

#[test]
fn handwritten_catalog_validation_skips_generated_breadth_steps() {
    let inventory = fixture_inventory(vec![fixture_test("gated_test", false)]);
    let mut step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--test", "gated_test"],
        "gated_test",
        false,
    );
    step.id = crate::verify::StepId::new("breadth.fixture");

    assert!(!validate_catalog(&inventory, &[step.clone()]).is_empty());
    assert!(validate_handwritten_catalog(&inventory, &[step]).is_empty());
}

fn source_gated_live_step(
    id: &'static str,
    package: &'static str,
    target: &'static str,
    args: Vec<&'static str>,
) -> Step {
    Step::command(id, "source-gated target fixture", "cargo", args).with_evidence(
        EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                package,
                CargoTestTarget::IntegrationTest(target),
            )],
        ),
    )
}

#[test]
fn live_inverse_source_feature_gates_require_the_exact_enabled_set() {
    let inventory =
        CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live Cargo inventory");
    for (package, target, expected_gate, valid_args, invalid_args) in [
        (
            "acacia-tilemap",
            "headless_asset_server",
            "all(+physics-2d,-render)",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "headless_asset_server",
                "--no-default-features",
                "--features",
                "physics-2d",
            ],
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "headless_asset_server",
                "--features",
                "physics-2d",
            ],
        ),
        (
            "acacia-model-import",
            "static_emit",
            "all(+mesh,-animation)",
            vec![
                "test",
                "-p",
                "acacia-model-import",
                "--test",
                "static_emit",
                "--no-default-features",
                "--features",
                "mesh",
            ],
            vec![
                "test",
                "-p",
                "acacia-model-import",
                "--test",
                "static_emit",
                "--features",
                "mesh,animation",
            ],
        ),
    ] {
        let metadata_target = inventory.packages[package]
            .targets
            .iter()
            .find(|candidate| candidate.name == target)
            .expect("live source-gated target");
        assert_eq!(
            metadata_target
                .source_feature_gate
                .as_ref()
                .map(FeaturePredicate::canonical)
                .as_deref(),
            Some(expected_gate)
        );

        let valid = source_gated_live_step("fixture.source-valid", package, target, valid_args);
        assert!(
            validate_catalog(&inventory, &[valid]).is_empty(),
            "{package}/{target} exact inverse configuration must be reachable"
        );

        let disabled =
            source_gated_live_step("fixture.source-disabled", package, target, invalid_args);
        let errors = validate_catalog(&inventory, &[disabled]);
        assert!(
            errors
                .iter()
                .any(|error| error.contains("disabled by source feature cfg")),
            "no claim can cover cfg-disabled {package}/{target}: {errors:?}"
        );
    }
}

#[test]
fn live_source_cfg_inventory_pins_feature_and_platform_projection() {
    let roots = CargoInventory::workspace_source_cfg_roots(&crate::workspace_root().unwrap())
        .expect("live source cfg roots");
    assert_eq!(roots.len(), 42, "source cfg roots: {roots:#?}");
    assert_eq!(
        roots
            .iter()
            .filter(|(_, _, predicate)| predicate.is_some())
            .count(),
        36
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| {
                package == "acacia-dev" && target == "backend_conformance"
            })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| { package == "acacia-dev" && target == "net_impairment" })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| { package == "acacia-dev" && target == "mutants" })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    let model_dirty = roots
        .iter()
        .find(|(package, target, _)| package == "acacia-import" && target == "model_dirty_tracking")
        .and_then(|(_, _, predicate)| predicate.as_ref())
        .expect("model dirty source predicate");
    assert_eq!(
        model_dirty.canonical(),
        "all(+import-worker-fixtures,any(+acacia-import-obj,all(+acacia-animation3d,+acacia-import-gltf)))"
    );
    for enabled in [
        BTreeSet::from([
            "acacia-import-obj".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
        BTreeSet::from([
            "acacia-animation3d".to_owned(),
            "acacia-import-gltf".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
    ] {
        assert!(model_dirty.matches(&enabled), "{enabled:?}");
    }
    for disabled in [
        BTreeSet::from(["acacia-import-obj".to_owned()]),
        BTreeSet::from([
            "acacia-import-gltf".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
    ] {
        assert!(!model_dirty.matches(&disabled), "{disabled:?}");
    }
}

#[test]
fn inventory_rejects_nonexistent_suite_targets() {
    let inventory = fixture_inventory(vec![fixture_test("real_test", false)]);
    let step = libtest_fixture_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--test",
            "missing_test",
            "--features",
            "gated",
        ],
        "missing_test",
        false,
    );
    let errors = validate_catalog(&inventory, &[step]);
    assert!(errors
        .iter()
        .any(|error| error.contains("no target matching test:missing_test")));
}

#[test]
fn inventory_reports_every_omitted_package_wide_target() {
    let inventory = fixture_inventory(vec![
        fixture_test("claimed", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--features", "gated"],
        "claimed",
        true,
    );
    let errors = validate_catalog(&inventory, &[step]);
    let coverage = errors
        .iter()
        .find(|error| error.contains("uncovered targets"))
        .expect("package-wide omission error");
    assert!(coverage.contains("omitted_a"));
    assert!(coverage.contains("omitted_b"));
}

#[test]
fn global_omissions_inventory_is_complete_and_deterministic() {
    let inventory = fixture_inventory(vec![
        fixture_test("covered", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let step = libtest_fixture_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--test",
            "covered",
            "--features",
            "gated",
        ],
        "covered",
        false,
    );
    assert_eq!(
        omissions::target_omissions(&inventory, &[step]),
        vec![
            "fixture:test:omitted_a [required-features=gated]",
            "fixture:test:omitted_b [required-features=gated]",
        ]
    );
}

#[test]
fn deferred_target_ledger_requires_exact_sorted_rationalized_omissions() {
    let inventory = fixture_inventory(vec![fixture_test("omitted", false)]);
    let target = "fixture:test:omitted [required-features=gated]";
    let rationale = "Deferred until an exact-evidence step owns this target.";
    let valid = format!("{target}\t{rationale}\n");
    assert!(omissions::validate_deferred_target_ledger_text(&inventory, &[], &valid).is_empty());

    let missing = omissions::validate_deferred_target_ledger_text(&inventory, &[], "");
    assert!(missing[0].contains("unreviewed Cargo target omissions"));

    let stale = format!("{target}\t{rationale}\nfixture:test:stale\t{rationale}\n");
    let stale_errors = omissions::validate_deferred_target_ledger_text(&inventory, &[], &stale);
    assert!(stale_errors
        .iter()
        .any(|error| error.contains("no longer omitted")));

    for invalid in [
        format!("{target}\n"),
        format!("{target}\t\n"),
        format!("{target}\t{rationale}\n{target}\t{rationale}\n"),
        format!("fixture:test:z\t{rationale}\n{target}\t{rationale}\n"),
        format!(" {target}\t{rationale}\n"),
    ] {
        let errors = omissions::validate_deferred_target_ledger_text(&inventory, &[], &invalid);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("deferred-target ledger"), "{errors:?}");
    }
}

#[test]
fn inventory_rejects_custom_harness_mislabeled_as_libtest() {
    let inventory = fixture_inventory(vec![fixture_test("acceptance", true)]);
    let step = libtest_fixture_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--test",
            "acceptance",
            "--features",
            "gated",
        ],
        "acceptance",
        false,
    );
    let errors = validate_catalog(&inventory, &[step]);
    assert!(errors.iter().any(|error| error.contains("custom harness")));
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

    let inventory = CargoInventory {
        packages: BTreeMap::from([("fixture".to_owned(), package)]),
    };
    let step = Step::command(
        "fixture.unsupported",
        "unsupported target",
        "cargo",
        vec!["test", "-p", "fixture", "--all-targets"],
    );
    assert!(validate_catalog(&inventory, &[step])
        .iter()
        .any(|error| error.contains("unsupported metadata target")));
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
    assert!(enabled_features("fixture", &package, &package_local)
        .unwrap()
        .contains("gated"));
}
