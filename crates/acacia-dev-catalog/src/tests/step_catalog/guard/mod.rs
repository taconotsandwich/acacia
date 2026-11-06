use super::*;
use crate::cargo_inventory::{FeaturePredicate, InventoryKind, InventoryPackage, ModuleTest};
use crate::step_catalog::live_catalog_steps;
use crate::step_catalog::omissions::{target_omissions, validate_deferred_target_ledger_text};
use crate::step_catalog::tests::{
    catalog_step, fixture_inventory, fixture_target, fixture_test, gated_module,
};

fn live_inventory() -> CargoInventory {
    CargoInventory::workspace(&acacia_dev_support::workspace_root().expect("workspace root"))
        .expect("workspace Cargo target inventory")
}

fn guard_error(inventory: &CargoInventory, command: &[&str]) -> String {
    validate(
        inventory,
        &[catalog_step("fixture.step", Some("libtest"), command)],
    )
    .expect_err("the guard rejects the step")
}

/// Packages with no features, each with one target named after it.
fn one_target_packages(
    packages: &[&str],
    target_kind: &str,
    kind: InventoryKind,
) -> CargoInventory {
    CargoInventory {
        packages: packages
            .iter()
            .map(|name| {
                let package = InventoryPackage {
                    features: BTreeMap::new(),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: vec![fixture_target(name, target_kind, kind.clone())],
                };
                ((*name).to_owned(), package)
            })
            .collect(),
    }
}

#[test]
fn verifier_cargo_targets_match_workspace_metadata() {
    let inventory = live_inventory();
    let steps = live_catalog_steps();
    let tests = cargo_tests(&inventory, &steps).expect("the live cargo test steps");
    let omissions = target_omissions(&inventory, &covered_targets(&inventory, &tests));
    assert!(
        omissions.windows(2).all(|pair| pair[0] < pair[1]),
        "global Cargo target omissions must be sorted and unique: {omissions:?}"
    );
    let deferral_errors =
        validate_deferred_target_ledger(&inventory, &covered_targets(&inventory, &tests));
    assert!(
        deferral_errors.is_empty(),
        "deferred Cargo target ledger mismatches:\n{}",
        deferral_errors.join("\n")
    );
    validate(&inventory, &steps).expect("the live catalog passes the Cargo test target guard");
}

#[test]
fn inventory_rejects_missing_required_features() {
    let inventory = fixture_inventory(vec![fixture_test("gated_test", false)]);
    let error = guard_error(
        &inventory,
        &["cargo", "test", "-p", "fixture", "--test", "gated_test"],
    );
    assert!(error.contains("requires features"), "{error}");
}

#[test]
fn live_inverse_module_feature_gates_require_the_exact_enabled_set() {
    let inventory = live_inventory();
    assert_inverse_module_gate(
        &inventory,
        "acacia-model-import",
        "static_emit",
        "all(+mesh,-animation)",
        &[
            "--test",
            "integration",
            "--no-default-features",
            "--features",
            "mesh",
            "--",
            "static_emit::",
        ],
        &[
            "--test",
            "integration",
            "--features",
            "mesh,animation",
            "--",
            "static_emit::",
        ],
    );
    assert_inverse_module_gate(
        &inventory,
        "acacia-tilemap",
        "headless_asset_server",
        "all(+physics-2d,-render)",
        &[
            "--test",
            "integration",
            "--no-default-features",
            "--features",
            "physics-2d",
            "--",
            "headless_asset_server::",
        ],
        &[
            "--test",
            "integration",
            "--features",
            "physics-2d",
            "--",
            "headless_asset_server::",
        ],
    );
}

/// A live `integration` test module whose gate excludes a feature: the
/// gate's canonical form, then the two steps of `assert_exact_inverse_steps`.
fn assert_inverse_module_gate(
    inventory: &CargoInventory,
    package: &str,
    module: &str,
    expected_gate: &str,
    valid_args: &[&str],
    invalid_args: &[&str],
) {
    let metadata_target = inventory.packages[package]
        .targets
        .iter()
        .find(|candidate| candidate.name == "integration")
        .expect("live integration target");
    assert_eq!(
        metadata_target
            .module_feature_gates
            .get(module)
            .map(|module| module.predicate.canonical())
            .as_deref(),
        Some(expected_gate)
    );
    let suite = format!("integration::{module}");
    assert_exact_inverse_steps(inventory, package, &suite, valid_args, invalid_args);
}

/// A step with exactly the gate's enabled set (`valid_args`) reaches the
/// suite, and a step that also enables an excluded feature (`invalid_args`)
/// is rejected as cfg-disabled.
fn assert_exact_inverse_steps(
    inventory: &CargoInventory,
    package: &str,
    suite: &str,
    valid_args: &[&str],
    invalid_args: &[&str],
) {
    let step = |id: &str, args: &[&str]| {
        let mut command = vec!["cargo", "test", "-p", package];
        command.extend_from_slice(args);
        catalog_step(id, Some("libtest"), &command)
    };
    assert!(
        cargo_tests(inventory, &[step("fixture.source-valid", valid_args)]).is_ok(),
        "{package}/{suite} exact inverse configuration must be reachable"
    );
    let errors = cargo_tests(inventory, &[step("fixture.source-disabled", invalid_args)])
        .expect_err("a cfg-disabled suite is rejected");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("disabled by source feature cfg")),
        "no step can run cfg-disabled {package}/{suite}: {errors:?}"
    );
}

#[test]
fn inventory_rejects_nonexistent_suite_targets() {
    let inventory = fixture_inventory(vec![fixture_test("real_test", false)]);
    let error = guard_error(
        &inventory,
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--test",
            "missing_test",
            "--features",
            "gated",
        ],
    );
    assert!(
        error.contains("no target matching test:missing_test"),
        "{error}"
    );
}

#[test]
fn inventory_rejects_custom_harness_mislabeled_as_libtest() {
    let inventory = fixture_inventory(vec![fixture_test("acceptance", true)]);
    let error = guard_error(
        &inventory,
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--test",
            "acceptance",
            "--features",
            "gated",
        ],
    );
    assert!(error.contains("custom harness"), "{error}");
}

#[test]
fn unsupported_broad_selection_fails_the_guard() {
    let mut unsupported = fixture_test("selected", false);
    unsupported.kind = InventoryKind::Unsupported("future-target".to_owned());
    unsupported.target_kind = "future-target".to_owned();
    unsupported.required_features.clear();
    let inventory = fixture_inventory(vec![unsupported]);
    let error = guard_error(
        &inventory,
        &["cargo", "test", "-p", "fixture", "--all-targets"],
    );
    assert!(error.contains("unsupported metadata target"), "{error}");
}

#[test]
fn native_window_coverage_preserves_libtest_targets_and_accounts_for_manual_harness() {
    let inventory = live_inventory();
    let steps = live_catalog_steps();
    let tests = cargo_tests(&inventory, &steps).expect("the live cargo test steps");
    assert!(
        !crate::rows::breadth_packages(&inventory)
            .unwrap()
            .contains("acacia-winit")
    );
    let window_omissions = target_omissions(&inventory, &covered_targets(&inventory, &tests))
        .into_iter()
        .filter(|target| target.starts_with("acacia-winit:"))
        .collect::<Vec<_>>();
    assert_eq!(
        window_omissions,
        [
            "acacia-winit:custom-test:native_lifecycle",
            "acacia-winit:example:ios_scene_lifecycle",
            "acacia-winit:example:multi_window",
        ]
    );

    let mut without_docs = tests.clone();
    without_docs.remove("fast.window-docs");
    let errors =
        validate_deferred_target_ledger(&inventory, &covered_targets(&inventory, &without_docs));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("acacia-winit:doc:acacia_winit")),
        "removing documentation coverage must fail: {errors:?}"
    );

    let mut broadened = steps
        .iter()
        .find(|step| step.id == "fast.window-library")
        .unwrap()
        .clone();
    broadened.command.retain(|word| word != "--lib");
    let errors = cargo_tests(&inventory, &[broadened]).expect_err("the broadened step is rejected");
    assert!(
        errors.iter().any(|error| error.contains("custom harness")),
        "a package-wide command cannot run the opt-in custom harness as library evidence: {errors:?}"
    );
}

#[test]
fn named_step_coverage_requires_an_executing_cargo_test_step() {
    // `acacia-editor-mcp` has only a binary target.
    let inventory = one_target_packages(&["acacia-editor-mcp"], "bin", InventoryKind::Binary);
    let named = BTreeSet::from(["acacia-editor-mcp".to_owned()]);
    let executed = |steps: &[CatalogStep]| {
        named_step_packages(&cargo_tests(&inventory, steps).expect("cargo test steps"))
    };

    let error = validate_named_step_execution(&named, &executed(&[])).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let breadth = catalog_step(
        "breadth.acacia-editor-mcp",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-editor-mcp"],
    );
    let error = validate_named_step_execution(&named, &executed(&[breadth])).unwrap_err();
    assert!(
        error.contains("no named non-breadth cargo test step executes"),
        "{error}"
    );

    let compile_only = catalog_step(
        "fast.editor-mcp-check",
        None,
        &["cargo", "test", "-p", "acacia-editor-mcp", "--no-run"],
    );
    let error = validate_named_step_execution(&named, &executed(&[compile_only])).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let executing = catalog_step(
        "fast.editor-mcp-tests",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-editor-mcp"],
    );
    validate_named_step_execution(&named, &executed(&[executing])).unwrap();
}

fn breadth_step(id: &str, package: &str) -> CatalogStep {
    CatalogStep {
        host: "macos-aarch64".to_owned(),
        ..catalog_step(
            id,
            Some("libtest"),
            &["cargo", "test", "-p", package, "--lib"],
        )
    }
}

/// What the breadth check reads of `steps`, whose packages each have only a
/// library.
fn breadth_check<R>(steps: &[CatalogStep], check: impl FnOnce(&[BreadthStep<'_>]) -> R) -> R {
    let inventory = one_target_packages(
        &["acacia-core", "acacia-pkg", "acacia-render"],
        "lib",
        InventoryKind::Library,
    );
    let tests = cargo_tests(&inventory, steps).expect("cargo test steps");
    check(&breadth_steps(steps, &tests))
}

#[test]
fn breadth_steps_are_mac_scoped_and_package_bound() {
    let packages = BTreeSet::from(["acacia-core".to_owned(), "acacia-render".to_owned()]);
    let active = |steps: &[CatalogStep]| {
        breadth_check(steps, |steps| active_breadth_packages(&packages, steps))
    };
    let valid = breadth_step("breadth.acacia-core", "acacia-core");
    assert_eq!(
        active(&[valid]).unwrap(),
        BTreeSet::from(["acacia-core".to_owned()])
    );

    let mismatched = breadth_step("breadth.acacia-render", "acacia-core");
    let error = active(&[mismatched]).unwrap_err();
    assert!(error.contains("breadth.acacia-core"), "{error}");

    let non_breadth = breadth_step("breadth.acacia-pkg", "acacia-pkg");
    let error = active(&[non_breadth]).unwrap_err();
    assert!(error.contains("not a breadth package"), "{error}");

    let wrong_host = CatalogStep {
        host: "any".to_owned(),
        ..breadth_step("breadth.acacia-core", "acacia-core")
    };
    let error = active(&[wrong_host]).unwrap_err();
    assert!(error.contains("Apple Silicon macOS"), "{error}");
}

#[test]
fn every_breadth_package_must_be_executed() {
    let packages = BTreeSet::from(["acacia-core".to_owned(), "acacia-pkg".to_owned()]);
    let check = |steps: &[CatalogStep]| {
        breadth_check(steps, |steps| validate_breadth_steps(&packages, steps))
    };
    let partial = breadth_step("breadth.acacia-core", "acacia-core");
    let error = check(&[partial]).unwrap_err();
    assert!(error.contains("missing=[\"acacia-pkg\"]"), "{error}");

    let complete = [
        breadth_step("breadth.acacia-core", "acacia-core"),
        breadth_step("breadth.acacia-pkg.full", "acacia-pkg"),
    ];
    check(&complete).unwrap();
}

/// Package `fixture`: a library and an integration test `suite` whose module
/// `gated_module` is gated on feature `gated`.
fn gated_module_inventory() -> CargoInventory {
    let mut suite = fixture_target("suite", "test", InventoryKind::IntegrationTest);
    suite.module_feature_gates = BTreeMap::from([(
        "gated_module".to_owned(),
        gated_module(
            "gated_module",
            FeaturePredicate::Feature("gated".to_owned()),
        ),
    )]);
    fixture_inventory(vec![
        fixture_target("fixture", "lib", InventoryKind::Library),
        suite,
    ])
}

/// The module check over one step per entry, each running
/// `cargo test -p fixture` with those arguments.
fn module_check(commands: &[&[&str]]) -> Result<(), String> {
    module_check_in(&gated_module_inventory(), commands)
}

fn module_check_in(inventory: &CargoInventory, commands: &[&[&str]]) -> Result<(), String> {
    let steps = commands
        .iter()
        .enumerate()
        .map(|(index, args)| {
            let command = [&["cargo", "test", "-p", "fixture"][..], args].concat();
            catalog_step(&format!("fixture.step-{index}"), None, &command)
        })
        .collect::<Vec<_>>();
    group_coverage(
        inventory,
        &cargo_tests(inventory, &steps).expect("cargo test steps"),
    )
}

#[test]
fn every_gated_module_of_an_executed_suite_must_be_reached() {
    let unreached: &[&[&[&str]]] = &[
        // The default features compile the module out.
        &[&[]],
        // A step that only builds the suite does not run it.
        &[&[], &["--features", "gated", "--no-run"]],
        // A filter selects the tests whose names contain it, and a test name
        // does not hold its target's.
        &[&["--features", "gated", "--", "suite::gated_module::"]],
        // With `--exact`, a filter selects the test it names.
        &[&["--features", "gated", "--", "--exact", "gated_module::"]],
        // `--ignored` runs only the ignored tests.
        &[&["--features", "gated", "--", "--ignored"]],
        // Without `--exact`, a skip excludes every test path containing it.
        &[&["--features", "gated", "--", "--skip", "gated"]],
    ];
    for commands in unreached {
        assert_eq!(
            module_check(commands),
            Err("feature-gated tests that no test-bearing cargo test step reaches: [\"fixture test:suite module gated_module (+gated)\"]".to_owned()),
            "{commands:?}"
        );
    }

    let reached: &[&[&[&str]]] = &[
        &[&["--features", "gated"]],
        &[
            &[],
            &["--features", "gated", "--", "other::", "gated_module::case"],
        ],
        &[&["--features", "gated", "--", "--skip", "gated", "--exact"]],
        &[&["--features", "gated", "--", "gated_module"]],
        &[&["--features", "gated", "--", "--exact", "gated_module::case"]],
        &[&["--features", "gated", "--", "--include-ignored"]],
    ];
    for commands in reached {
        assert_eq!(module_check(commands), Ok(()), "{commands:?}");
    }
}

#[test]
fn every_gate_of_a_suites_tests_must_be_reached() {
    let mut inventory = gated_module_inventory();
    let package = inventory.packages.get_mut("fixture").unwrap();
    package.features.insert("quic".to_owned(), Vec::new());
    let suite = package
        .targets
        .iter_mut()
        .find(|target| target.name == "suite")
        .unwrap();
    let quic_test = |name: &str| ModuleTest {
        name: name.to_owned(),
        gate: Some(FeaturePredicate::Feature("quic".to_owned())),
        ignored: false,
    };
    suite
        .module_feature_gates
        .get_mut("gated_module")
        .unwrap()
        .tests
        .push(quic_test("gated_module::quic_case"));
    suite.ungated_tests.push(quic_test("root_quic"));
    let unreached = |labels: &[&str]| {
        Err(format!(
            "feature-gated tests that no test-bearing cargo test step reaches: {:?}",
            labels
                .iter()
                .map(|label| format!("fixture test:suite {label}"))
                .collect::<Vec<_>>()
        ))
    };
    let check = |commands: &[&[&str]]| module_check_in(&inventory, commands);
    let module_quic = "module gated_module (+gated) tests (+quic)";
    let root_quic = "tests (+quic)";
    assert_eq!(
        check(&[&["--features", "gated"]]),
        unreached(&[module_quic, root_quic])
    );
    assert_eq!(
        check(&[&["--features", "gated,quic", "--", "quic_case"]]),
        unreached(&["module gated_module (+gated)", root_quic])
    );
    assert_eq!(
        check(&[&["--features", "quic"]]),
        unreached(&["module gated_module (+gated)", module_quic])
    );
    assert_eq!(
        check(&[
            &["--features", "gated"],
            &["--features", "gated,quic", "--", "quic"]
        ]),
        Ok(())
    );
    assert_eq!(check(&[&["--features", "gated,quic"]]), Ok(()));
}

#[test]
fn a_deferred_suite_is_exempt_from_the_module_check() {
    let inventory = gated_module_inventory();
    let steps = [catalog_step(
        "fixture.step",
        None,
        &["cargo", "test", "-p", "fixture", "--lib"],
    )];
    let tests = cargo_tests(&inventory, &steps).expect("cargo test steps");
    assert!(
        validate_deferred_target_ledger_text(
            &inventory,
            &covered_targets(&inventory, &tests),
            "fixture:test:suite\tDeferred until a step runs its gated module.\n",
        )
        .is_empty()
    );
    assert_eq!(group_coverage(&inventory, &tests), Ok(()));
}
