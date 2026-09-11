use std::collections::{BTreeMap, BTreeSet};

use super::*;

fn target(kind: InventoryKind) -> InventoryTarget {
    let uses_libtest_harness = !matches!(
        &kind,
        InventoryKind::CustomHarness | InventoryKind::CustomBuild | InventoryKind::Unsupported(_)
    );
    InventoryTarget {
        name: "fixture-target".to_owned(),
        target_kind: match &kind {
            InventoryKind::Library => "lib",
            InventoryKind::Binary => "bin",
            InventoryKind::IntegrationTest | InventoryKind::CustomHarness => "test",
            InventoryKind::Example => "example",
            InventoryKind::Bench => "bench",
            InventoryKind::CustomBuild => "custom-build",
            InventoryKind::Unsupported(_) => "unsupported",
        }
        .to_owned(),
        kind,
        required_features: BTreeSet::from(["gated".to_owned()]),
        source_feature_gate: None,
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness,
        doctest: true,
    }
}

fn package(target: InventoryTarget) -> InventoryPackage {
    InventoryPackage {
        features: BTreeMap::from([
            ("default".to_owned(), vec!["gated".to_owned()]),
            ("gated".to_owned(), Vec::new()),
            (
                "optional-dep".to_owned(),
                vec!["dep:optional-dep".to_owned()],
            ),
        ]),
        dependency_features: BTreeMap::from([("optional-dep".to_owned(), true)]),
        dependency_available_features: BTreeMap::from([(
            "optional-dep".to_owned(),
            BTreeSet::from(["feature".to_owned()]),
        )]),
        targets: vec![target],
    }
}

#[test]
fn invalid_foreign_feature_scope_cannot_claim_default_reachability() {
    let package = package(target(InventoryKind::Binary));
    let first = cargo_command_selection(
        CargoSelectionCommand::Check,
        &["check", "-p", "fixture", "--features", "missing/feature"],
    )
    .unwrap();
    assert!(enabled_features("fixture", &package, &first.cargo).is_err());
    let second = cargo_command_selection(
        CargoSelectionCommand::Check,
        &[
            "check",
            "-p",
            "fixture",
            "--all-features",
            "--features",
            "missing/feature",
        ],
    )
    .unwrap();
    assert!(enabled_features("fixture", &package, &second.cargo).is_err());
}

#[test]
fn dependency_scoped_cli_features_are_unreachable_without_dependency_metadata() {
    let mut package = package(target(InventoryKind::Binary));
    package.dependency_features.clear();
    package.dependency_available_features.clear();
    for args in [
        ["check", "-p", "fixture", "-Foptional-dep/feature"],
        ["check", "-p", "fixture", "-Foptional-dep?/feature"],
    ] {
        let selection = cargo_command_selection(CargoSelectionCommand::Check, &args).unwrap();
        assert!(enabled_features("fixture", &package, &selection.cargo).is_err());
    }
}

#[test]
fn cargo_tests_share_exact_metadata_selector_semantics() {
    let mut binary = target(InventoryKind::Binary);
    binary.tested_by_default = false;
    let tests = cargo_command_selection(
        CargoSelectionCommand::Test,
        &["test", "-p", "fixture", "--tests"],
    )
    .unwrap();
    assert!(!selection_reaches_target(
        CargoSelectionCommand::Test,
        &tests,
        &binary
    ));

    let mut benchmark = target(InventoryKind::Bench);
    benchmark.benched_by_default = true;
    for selection in [
        cargo_command_selection(
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--bench", "fixture-target"],
        ),
        cargo_command_selection(
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--benches"],
        ),
    ] {
        assert!(selection_reaches_target(
            CargoSelectionCommand::Test,
            &selection.unwrap(),
            &benchmark
        ));
    }

    let mut example = target(InventoryKind::Example);
    example.tested_by_default = true;
    assert!(selection_reaches_target(
        CargoSelectionCommand::Test,
        &tests,
        &example
    ));
}

#[test]
fn doctest_selection_requires_live_doctest_metadata() {
    let mut library = target(InventoryKind::Library);
    library.doctest = false;
    let selection = cargo_command_selection(
        CargoSelectionCommand::Test,
        &["test", "-p", "fixture", "--doc"],
    )
    .unwrap();
    assert!(!selection_reaches_target(
        CargoSelectionCommand::Test,
        &selection,
        &library
    ));
}

#[test]
fn exact_package_rejects_manifest_and_configuration_overrides() {
    assert!(exact_cargo_package(&[
        "check",
        "-p",
        "fixture",
        "--manifest-path",
        "other/Cargo.toml"
    ])
    .is_err());
    assert!(exact_cargo_package(&["check", "-p", "fixture", "--config", "build.jobs=1"]).is_err());
}

#[test]
fn command_specific_grammar_rejects_wrong_and_unknown_options() {
    let target = target(InventoryKind::Binary);
    let package = package(target.clone());
    for (id, args) in [
        (
            "fixture.invalid-option",
            vec![
                "check",
                "-p",
                "fixture",
                "--features",
                "gated",
                "--not-a-cargo-option",
            ],
        ),
        (
            "fixture.test-only-build-option",
            vec!["build", "-p", "fixture", "--features", "gated", "--no-run"],
        ),
    ] {
        let step = Step::command(id, "fixture invalid command", "cargo", args);
        assert!(!step_reaches_target(&step, "fixture", &package, &target));
    }

    let clippy = Step::command(
        "fixture.clippy",
        "fixture clippy",
        "cargo",
        vec!["clippy", "--no-deps", "-p", "fixture", "--all-targets"],
    );
    assert!(step_reaches_target(&clippy, "fixture", &package, &target));
}

#[test]
fn malformed_harness_arguments_cannot_claim_feature_reachability() {
    let target = target(InventoryKind::IntegrationTest);
    let package = package(target.clone());
    let step = Step::command(
        "fixture.invalid-harness",
        "fixture invalid harness",
        "cargo",
        vec![
            "test",
            "-p",
            "fixture",
            "--features",
            "gated",
            "--test",
            "fixture-target",
            "--",
            "--not-a-libtest-option",
        ],
    );

    assert!(!step_reaches_target(&step, "fixture", &package, &target));
}

#[test]
fn live_source_feature_configurations_are_distinct_and_canonical() {
    let inventory =
        CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live inventory");
    let configurations = feature_configurations(&[], &inventory).unwrap();
    let source = configurations
        .iter()
        .filter(|configuration| {
            configuration
                .identity()
                .configuration()
                .starts_with("source=")
        })
        .collect::<Vec<_>>();
    let identities = source
        .iter()
        .map(|configuration| {
            let identity = configuration.identity();
            format!(
                "{}:{}:{}",
                identity.package(),
                identity.target(),
                identity.configuration()
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(identities, [
        "acacia-cli:integration-test:test:project_test_process:source=+test",
        "acacia-http:integration-test:test:ffi:source=+ffi",
        "acacia-import:integration-test:test:model_dirty_tracking:source=all(+import-worker-fixtures,any(+acacia-import-obj,all(+acacia-animation3d,+acacia-import-gltf)))",
        "acacia-input:integration-test:test:provider_conformance_feature:source=+test-support",
        "acacia-model-import:integration-test:test:static_emit:source=all(+mesh,-animation)",
        "acacia-net:integration-test:test:authority:source=+authority",
        "acacia-net:integration-test:test:ffi:source=+ffi",
        "acacia-net:integration-test:test:integration:source=all(+authority,+interest,+interpolation,+prediction,+replication,+rpc)",
        "acacia-net:integration-test:test:interpolation:source=+interpolation",
        "acacia-net:integration-test:test:managed_play_admission:source=+managed-replication",
        "acacia-net:integration-test:test:prediction:source=+prediction",
        "acacia-net:integration-test:test:replication:source=+replication",
        "acacia-net:integration-test:test:replication_budget:source=+replication",
        "acacia-net:integration-test:test:rpc:source=+rpc",
        "acacia-net:integration-test:test:schedule_ordering:source=all(+authority,+interest,+interpolation,+replication,+rpc)",
        "acacia-net:integration-test:test:w45_review:source=all(+authority,+interest,+replication)",
        "acacia-play-child:integration-test:test:project_play:source=+play-backend",
        "acacia-script-cs:integration-test:test:dotnet_hosting:source=+dotnet",
        "acacia-script-cs:integration-test:test:nativeaot_hosting:source=+dotnet",
        "acacia-script-cs:integration-test:test:script_lifecycle:source=+dotnet",
        "acacia-scripting-ffi:integration-test:test:collections_ffi_smoke:source=+acacia-collections",
        "acacia-tilemap:integration-test:test:headless_asset_server:source=all(+physics-2d,-render)",
    ], "source feature predicates not implied by Cargo required-features");
}

#[test]
fn live_inverse_source_gate_controls_formal_reachability() {
    let inventory =
        CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live inventory");
    let package = &inventory.packages["acacia-tilemap"];
    let target = package
        .targets
        .iter()
        .find(|target| target.name == "headless_asset_server")
        .expect("headless tilemap suite");
    let reachable = Step::command(
        "fixture.tilemap-headless",
        "tilemap headless inverse",
        "cargo",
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
    );
    assert!(step_reaches_target(
        &reachable,
        "acacia-tilemap",
        package,
        target
    ));

    let default_render = Step::command(
        "fixture.tilemap-default-render",
        "tilemap default render",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-tilemap",
            "--test",
            "headless_asset_server",
            "--features",
            "physics-2d",
        ],
    );
    assert!(!step_reaches_target(
        &default_render,
        "acacia-tilemap",
        package,
        target
    ));
}
