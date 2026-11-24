use std::collections::{BTreeMap, BTreeSet};

use super::*;
use acacia_dev_catalog::cargo_inventory::{FeaturePredicate, InventoryPackage, ModuleTest};
use acacia_dev_catalog::test_support::{catalog_step, gated_module};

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
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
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

/// The workspace of the one package `fixture`.
fn workspace(package: InventoryPackage) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([("fixture".to_owned(), package)]),
    }
}

/// Whether a step running `command` reaches `target` of `package_name`.
fn step_reaches_target(
    command: &[&str],
    inventory: &CargoInventory,
    package_name: &str,
    target: &InventoryTarget,
) -> bool {
    let step = catalog_step("fixture.step", None, command);
    step_reach(&step, inventory).is_some_and(|reach| reach.reaches(package_name, target))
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
fn source_overrides_cannot_claim_feature_reachability() {
    let target = target(InventoryKind::Binary);
    let inventory = workspace(package(target.clone()));
    assert!(step_reaches_target(
        &["cargo", "check", "-p", "fixture"],
        &inventory,
        "fixture",
        &target
    ));
    for command in [
        &[
            "cargo",
            "check",
            "-p",
            "fixture",
            "--manifest-path",
            "other/Cargo.toml",
        ][..],
        &[
            "cargo",
            "check",
            "-p",
            "fixture",
            "--config",
            "build.jobs=1",
        ],
    ] {
        assert!(
            !step_reaches_target(command, &inventory, "fixture", &target),
            "{command:?}"
        );
    }
}

#[test]
fn command_specific_grammar_rejects_wrong_and_unknown_options() {
    let target = target(InventoryKind::Binary);
    let inventory = workspace(package(target.clone()));
    for command in [
        &[
            "cargo",
            "check",
            "-p",
            "fixture",
            "--features",
            "gated",
            "--not-a-cargo-option",
        ][..],
        &[
            "cargo",
            "build",
            "-p",
            "fixture",
            "--features",
            "gated",
            "--no-run",
        ],
    ] {
        assert!(!step_reaches_target(
            command, &inventory, "fixture", &target
        ));
    }

    assert!(step_reaches_target(
        &[
            "cargo",
            "clippy",
            "--no-deps",
            "-p",
            "fixture",
            "--all-targets"
        ],
        &inventory,
        "fixture",
        &target
    ));
}

#[test]
fn malformed_harness_arguments_cannot_claim_feature_reachability() {
    let target = target(InventoryKind::IntegrationTest);
    let inventory = workspace(package(target.clone()));
    let command = [
        "cargo",
        "test",
        "-p",
        "fixture",
        "--features",
        "gated",
        "--test",
        "fixture-target",
        "--",
        "--not-a-libtest-option",
    ];

    assert!(!step_reaches_target(
        &command, &inventory, "fixture", &target
    ));
}

#[test]
fn live_source_feature_configurations_are_distinct_and_canonical() {
    let inventory = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap())
        .expect("live inventory");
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
    assert_eq!(
        identities,
        [
            "acacia-acceptance:library:lib:acacia_acceptance:source=+harness",
            "acacia-editor-app:library:lib:acacia_editor_app:source=+editor-package-acacia-editor",
            "acacia-net:integration-test:test:managed_play_admission:source=+script-replication",
            "acacia-play-child:integration-test:test:integration:source=+play-backend",
            "acacia-script-cs:integration-test:test:dotnet_hosting:source=+dotnet",
            "acacia-script-cs:integration-test:test:script_lifecycle:source=+dotnet",
            "acacia-shader-aot:library:lib:acacia_shader_aot:source=+acacia-rendering",
            "acacia-tween:integration-test:test:admission_storage:source=+dimension-3d",
            "acacia-tween:integration-test:test:hierarchy_reprovisioning:source=+dimension-3d",
            "acacia-tween:integration-test:test:material_targets:source=+material",
            "acacia-tween:integration-test:test:performance:source=+dimension-3d",
            "acacia-tween:integration-test:test:scale:source=+dimension-3d",
            "acacia-tween:integration-test:test:ui_image_targets:source=all(+test-fixtures,+ui)",
            "acacia-tween:integration-test:test:ui_targets:source=all(+test-fixtures,+ui)",
        ],
        "source feature predicates not implied by Cargo required-features"
    );
}

#[test]
fn live_inverse_module_gate_controls_formal_reachability() {
    let inventory = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap())
        .expect("live inventory");
    let headless_reachable = |command: &[&str]| {
        feature_configurations(&[catalog_step("fixture.step", None, command)], &inventory)
            .unwrap()
            .into_iter()
            .find(|configuration| {
                let identity = configuration.identity();
                identity.package() == "acacia-tilemap"
                    && identity.target() == "integration-test:test:integration"
                    && identity.configuration()
                        == "module=headless_asset_server;source=all(+physics-2d,-render)"
            })
            .expect("headless tilemap module configuration")
            .is_reachable()
    };
    assert!(headless_reachable(&[
        "cargo",
        "test",
        "-p",
        "acacia-tilemap",
        "--test",
        "integration",
        "--no-default-features",
        "--features",
        "physics-2d",
        "--",
        "headless_asset_server::",
    ]));

    assert!(!headless_reachable(&[
        "cargo",
        "test",
        "-p",
        "acacia-tilemap",
        "--test",
        "integration",
        "--features",
        "physics-2d",
    ]));
}

#[test]
fn module_gates_are_reachable_through_their_features_and_filters() {
    let mut suite = target(InventoryKind::IntegrationTest);
    suite.required_features.clear();
    let gated = FeaturePredicate::Feature("gated".to_owned());
    suite.module_feature_gates = BTreeMap::from([
        (
            "gated_module".to_owned(),
            gated_module("gated_module", gated.clone()),
        ),
        (
            "inverse_module".to_owned(),
            gated_module("inverse_module", FeaturePredicate::Not(Box::new(gated))),
        ),
    ]);
    let inventory = workspace(package(suite));
    let modules = |command: &[&str]| {
        feature_configurations(&[catalog_step("fixture.step", None, command)], &inventory)
            .unwrap()
            .into_iter()
            .filter(|configuration| {
                configuration
                    .identity()
                    .configuration()
                    .starts_with("module=")
            })
            .map(|configuration| {
                (
                    configuration.identity().configuration().to_owned(),
                    configuration.is_reachable(),
                )
            })
            .collect::<Vec<_>>()
    };
    for (command, gated_reachable, inverse_reachable) in [
        // The default features enable `gated`.
        (&["cargo", "test", "-p", "fixture"][..], true, false),
        (
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--no-default-features",
                "--",
                "inverse_module::",
            ],
            false,
            true,
        ),
        // A filter selects the tests whose names contain it.
        (
            &["cargo", "test", "-p", "fixture", "--", "gated_module"],
            true,
            false,
        ),
    ] {
        assert_eq!(
            modules(command),
            [
                (
                    "module=gated_module;source=+gated".to_owned(),
                    gated_reachable
                ),
                (
                    "module=inverse_module;source=-gated".to_owned(),
                    inverse_reachable
                ),
            ],
            "{command:?}"
        );
    }
}

#[test]
fn each_gate_of_a_suites_tests_is_a_configuration() {
    let gated_test = |name: &str, feature: &str| ModuleTest {
        name: name.to_owned(),
        gate: Some(FeaturePredicate::Feature(feature.to_owned())),
        ignored: false,
    };
    let mut suite = target(InventoryKind::IntegrationTest);
    let mut module = gated_module(
        "gated_module",
        FeaturePredicate::Feature("gated".to_owned()),
    );
    module
        .tests
        .push(gated_test("gated_module::with_dep", "optional-dep"));
    suite.module_feature_gates = BTreeMap::from([("gated_module".to_owned(), module)]);
    suite.ungated_tests = vec![
        gated_test("root_gated", "gated"),
        gated_test("root_dep", "optional-dep"),
    ];
    let groups = |suite: &InventoryTarget, args: &[&str]| {
        let inventory = workspace(package(suite.clone()));
        let command = [&["cargo", "test", "-p", "fixture"][..], args].concat();
        feature_configurations(&[catalog_step("fixture.step", None, &command)], &inventory)
            .unwrap()
            .into_iter()
            .filter(|configuration| {
                let identity = configuration.identity().configuration();
                identity.starts_with("module=") || identity.starts_with("test=")
            })
            .map(|configuration| {
                (
                    configuration.identity().configuration().to_owned(),
                    configuration.is_reachable(),
                )
            })
            .collect::<Vec<_>>()
    };
    let module = "module=gated_module;source=+gated";
    let module_dep = "module=gated_module;source=+gated;test=+optional-dep";
    let reach = |reached: &[(&str, bool)]| {
        reached
            .iter()
            .map(|(identity, reachable)| ((*identity).to_owned(), *reachable))
            .collect::<Vec<_>>()
    };
    // The suite requires `gated`, which leaves the tests with a gate of
    // their own other than it.
    assert_eq!(
        groups(&suite, &[]),
        reach(&[(module_dep, false), ("test=+optional-dep", false)])
    );
    assert_eq!(
        groups(&suite, &["--features", "optional-dep"]),
        reach(&[(module_dep, true), ("test=+optional-dep", true)])
    );
    suite.required_features.clear();
    assert_eq!(
        groups(&suite, &["--", "--exact", "gated_module::case"]),
        reach(&[
            (module, true),
            (module_dep, false),
            ("test=+gated", false),
            ("test=+optional-dep", false)
        ])
    );
}

#[test]
fn only_a_step_that_runs_a_module_test_reaches_the_module() {
    let mut suite = target(InventoryKind::IntegrationTest);
    suite.required_features.clear();
    suite.module_feature_gates = BTreeMap::from([(
        "gated_module".to_owned(),
        gated_module(
            "gated_module",
            FeaturePredicate::Feature("gated".to_owned()),
        ),
    )]);
    let inventory = workspace(package(suite));
    let reachable = |command: &[&str]| {
        feature_configurations(&[catalog_step("fixture.step", None, command)], &inventory)
            .unwrap()
            .into_iter()
            .find(|configuration| {
                configuration
                    .identity()
                    .configuration()
                    .starts_with("module=")
            })
            .expect("the module configuration")
            .is_reachable()
    };
    for command in [
        &["cargo", "check", "-p", "fixture", "--tests"][..],
        &["cargo", "build", "-p", "fixture", "--all-targets"],
        &["cargo", "clippy", "-p", "fixture", "--all-targets"],
        &["cargo", "test", "-p", "fixture", "--no-run"],
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--",
            "--exact",
            "gated_module::",
        ],
        &["cargo", "test", "-p", "fixture", "--", "--ignored"],
        &["cargo", "test", "-p", "fixture", "--", "--skip", "case"],
    ] {
        assert!(!reachable(command), "{command:?}");
    }
    for command in [
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--",
            "--exact",
            "gated_module::case",
        ][..],
        &["cargo", "test", "-p", "fixture", "--", "--include-ignored"],
        &["cargo", "nextest", "run", "-p", "fixture"],
    ] {
        assert!(reachable(command), "{command:?}");
    }
}

#[test]
fn module_gates_the_required_features_imply_are_not_configurations() {
    // The suite requires `gated`.
    let mut suite = target(InventoryKind::IntegrationTest);
    suite.module_feature_gates = BTreeMap::from([(
        "gated_module".to_owned(),
        gated_module(
            "gated_module",
            FeaturePredicate::Feature("gated".to_owned()),
        ),
    )]);
    let inventory = workspace(package(suite));
    let configurations = feature_configurations(&[], &inventory).unwrap();
    assert_eq!(
        configurations
            .iter()
            .map(|configuration| configuration.identity().configuration())
            .collect::<Vec<_>>(),
        ["required=gated"]
    );
}

#[path = "fixture_builds.rs"]
mod fixture_builds;

mod multiple_packages;
