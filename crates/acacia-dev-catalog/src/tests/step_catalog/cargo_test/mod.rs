use super::*;
use crate::cargo_inventory::{FeaturePredicate, InventoryKind};
use crate::step_catalog::tests::{catalog_step, fixture_inventory, fixture_target, fixture_test, gated_module};

/// Package `fixture`: a library, an example, and a custom-harness test gated
/// on feature `gated`.
fn inventory() -> CargoInventory {
    fixture_inventory(vec![
        fixture_target("fixture", "lib", InventoryKind::Library),
        fixture_target("demo", "example", InventoryKind::Example),
        fixture_test("acceptance", true),
    ])
}

fn classified(kind: Option<&str>, command: &[&str]) -> Option<Result<CargoTest, Vec<String>>> {
    cargo_test(&inventory(), &catalog_step("fixture.step", kind, command))
}

fn error(kind: Option<&str>, command: &[&str]) -> String {
    classified(kind, command)
        .expect("a cargo test step")
        .expect_err("a rejected cargo test step")
        .join("\n")
}

fn runs(custom: bool, targets: &[ExecutingTarget]) -> Option<Result<CargoTest, Vec<String>>> {
    Some(Ok(CargoTest {
        package: "fixture".to_owned(),
        custom,
        targets: targets.iter().cloned().collect(),
        test_groups: BTreeSet::new(),
    }))
}

#[test]
fn a_cargo_test_step_runs_one_exact_package() {
    for command in [
        &["cargo", "test", "-p", "fixture", "--lib"][..],
        &[
            "cargo",
            "nextest",
            "run",
            "--package=fixture",
            "--lib",
            "--no-fail-fast",
        ],
        // Harness arguments after `--` name tests, not packages.
        &["cargo", "test", "-p", "fixture", "--lib", "--", "--exact", "other"],
    ] {
        assert_eq!(
            classified(None, command),
            runs(false, &[ExecutingTarget::Library]),
            "{command:?}"
        );
    }

    for command in [
        &["cargo", "build", "-p", "fixture"][..],
        &["cargo", "run", "-p", "fixture"],
        &["dotnet", "test", "fixture.csproj"],
        &["test", "-p", "fixture"],
    ] {
        assert_eq!(classified(None, command), None, "{command:?}");
    }

    for (command, expected) in [
        (
            &["cargo", "test", "-p", "fixture", "-p", "other"][..],
            "requires one exact package, found {\"fixture\", \"other\"}",
        ),
        (&["cargo", "test", "--lib"], "requires one exact package, found {}"),
        (&["cargo", "test", "--workspace"], "workspace or exclusion"),
        (&["cargo", "test", "--all"], "workspace or exclusion"),
        (
            &["cargo", "test", "--workspace", "--exclude", "other"],
            "workspace or exclusion",
        ),
        (
            &["cargo", "test", "-p", "fixture", "--exclude", "other"],
            "workspace or exclusion",
        ),
        (
            &["cargo", "test", "-p", "fixture", "--manifest-path", "other/Cargo.toml"],
            "source or lockfile overrides",
        ),
        (
            &["cargo", "test", "-p", "fixture", "--config", "build.jobs=1"],
            "source or lockfile overrides",
        ),
        (
            &["cargo", "test", "-p", "fixture", "--lockfile-path", "other.lock"],
            "source or lockfile overrides",
        ),
        (
            &["cargo", "test", "-p", "fixture", "-Zunstable-options"],
            "source or lockfile overrides",
        ),
        (&["cargo", "test", "-p", "missing"], "no workspace package `missing`"),
        (
            &["cargo", "test", "-p", "fixture", "--future-option"],
            "unparsed Cargo option",
        ),
        (
            &["cargo", "test", "-p", "fixture", "--", "-p", "other"],
            "unknown or unmodeled harness option `-p`",
        ),
    ] {
        let error = error(None, command);
        assert!(
            error.starts_with("fixture.step: ") && error.contains(expected),
            "{command:?}: {error}"
        );
    }
}

#[test]
fn a_libtest_step_runs_only_libtest_suites() {
    assert_eq!(
        classified(None, &["cargo", "test", "-p", "fixture"]),
        runs(false, &[ExecutingTarget::Library])
    );
    assert_eq!(
        error(None, &["cargo", "test", "-p", "fixture", "--features", "gated"]),
        "fixture.step: Cargo target `custom-test:acceptance` uses a custom harness, not libtest"
    );
    assert_eq!(
        classified(None, &["cargo", "test", "-p", "fixture", "--example", "demo"]),
        runs(false, &[ExecutingTarget::Example("demo".to_owned())])
    );
    assert_eq!(
        classified(
            None,
            &["cargo", "test", "-p", "fixture", "--all-targets", "--no-fail-fast"]
        ),
        runs(
            false,
            &[ExecutingTarget::Library, ExecutingTarget::Example("demo".to_owned())]
        )
    );

    // A step that only builds its targets runs no suite.
    assert_eq!(
        classified(
            None,
            &["cargo", "test", "-p", "fixture", "--example", "demo", "--no-run"]
        ),
        runs(false, &[ExecutingTarget::Example("demo".to_owned())])
    );
}

#[test]
fn a_step_runs_every_test_whichever_fails() {
    let both = [ExecutingTarget::Library, ExecutingTarget::Example("demo".to_owned())];
    assert_eq!(
        error(None, &["cargo", "test", "-p", "fixture", "--all-targets"]),
        "fixture.step: runs 2 test targets without `--no-fail-fast`, so its first failing target hides the rest"
    );
    assert_eq!(
        error(None, &["cargo", "nextest", "run", "-p", "fixture", "--lib"]),
        "fixture.step: nextest runs without `--no-fail-fast`, so its first failing test cancels the rest"
    );
    for (command, targets) in [
        // One target has no other target to hide.
        (&["cargo", "test", "-p", "fixture", "--lib"][..], &both[..1]),
        (
            &["cargo", "test", "-p", "fixture", "--all-targets", "--no-fail-fast"],
            &both[..],
        ),
        (
            &["cargo", "nextest", "run", "-p", "fixture", "--lib", "--no-fail-fast"],
            &both[..1],
        ),
        // A step that only builds runs no test.
        (
            &["cargo", "test", "-p", "fixture", "--all-targets", "--no-run"],
            &both[..],
        ),
        (
            &["cargo", "nextest", "run", "-p", "fixture", "--lib", "--no-run"],
            &both[..1],
        ),
    ] {
        assert_eq!(classified(None, command), runs(false, targets), "{command:?}");
    }
}

#[test]
fn example_and_bench_tests_follow_their_declared_harness() {
    for (target_kind, kind, selector, executed) in [
        (
            "example",
            InventoryKind::Example,
            "--example",
            ExecutingTarget::Example("workload".into()),
        ),
        (
            "bench",
            InventoryKind::Bench,
            "--bench",
            ExecutingTarget::Bench("workload".into()),
        ),
    ] {
        for harness in [true, false] {
            let mut target = fixture_target("workload", target_kind, kind.clone());
            target.uses_libtest_harness = harness;
            let inventory = fixture_inventory(vec![target]);
            let step = catalog_step(
                "fixture.step",
                Some("libtest"),
                &["cargo", "test", "-p", "fixture", selector, "workload"],
            );
            let classified = cargo_test(&inventory, &step);
            if harness {
                assert_eq!(classified, runs(false, std::slice::from_ref(&executed)));
            } else {
                assert_eq!(
                    classified,
                    Some(Err(vec![format!(
                        "fixture.step: Cargo target `{target_kind}:workload` uses a custom harness, not libtest"
                    )]))
                );
            }
        }
    }
}

#[test]
fn a_custom_harness_step_runs_its_one_target() {
    let command = [
        "cargo",
        "test",
        "-p",
        "fixture",
        "--test",
        "acceptance",
        "--features",
        "gated",
        "--",
        "--tags",
        "smoke",
    ];
    let acceptance = [ExecutingTarget::CustomHarness("acceptance".to_owned())];
    assert_eq!(classified(None, &command), runs(true, &acceptance));
    for kind in ["libtest", "nextest"] {
        assert_eq!(
            error(Some(kind), &command),
            format!("fixture.step: Cargo target `test:acceptance` uses a custom harness, not {kind}")
        );
    }

    for (command, selected) in [
        (&["cargo", "test", "-p", "fixture", "--test", "acceptance"][..], "[]"),
        (
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--test",
                "acceptance",
                "--lib",
                "--features",
                "gated",
            ],
            "[Library, CustomHarness(\"acceptance\")]",
        ),
    ] {
        assert_eq!(
            error(None, command),
            format!(
                "fixture.step: a custom-harness step must select exactly one Cargo custom-harness target, selected {selected}"
            )
        );
    }
}

#[test]
fn named_selectors_must_reach_a_target() {
    assert_eq!(
        error(None, &["cargo", "test", "-p", "fixture", "--benches"]),
        "fixture.step: Cargo target selectors match no reachable metadata target"
    );
    assert_eq!(
        error(None, &["cargo", "test", "-p", "fixture", "--bin", "tool", "--lib"]),
        "fixture.step: Cargo metadata has no target matching bin:tool"
    );
}

#[test]
fn a_filter_cannot_select_a_module_the_enabled_features_compile_out() {
    let mut suite = fixture_target("suite", "test", InventoryKind::IntegrationTest);
    suite.module_feature_gates = BTreeMap::from([(
        "gated_module".to_owned(),
        gated_module("gated_module", FeaturePredicate::Feature("gated".to_owned())),
    )]);
    let inventory = fixture_inventory(vec![suite]);
    let classified = |features: &[&str]| {
        let command = [
            &["cargo", "test", "-p", "fixture", "--test", "suite"][..],
            features,
            &["--", "gated_module::case"],
        ]
        .concat();
        cargo_test(&inventory, &catalog_step("fixture.step", None, &command))
    };

    assert_eq!(
        classified(&[]),
        Some(Err(vec![
            "fixture.step: suite test:suite module `gated_module` selected by filter `gated_module::case` is disabled by source feature cfg `+gated`, enabled features are {}"
                .to_owned()
        ]))
    );
    assert_eq!(
        classified(&["--features", "gated"]),
        Some(Ok(CargoTest {
            package: "fixture".to_owned(),
            custom: false,
            targets: BTreeSet::from([ExecutingTarget::IntegrationTest("suite".to_owned())]),
            test_groups: BTreeSet::from([("suite".to_owned(), Some("gated_module".to_owned()), None)]),
        }))
    );
}

#[test]
fn a_filter_may_select_a_module_another_executed_target_builds() {
    let gate = FeaturePredicate::Feature("gated".to_owned());
    let mut suite = fixture_target("suite", "test", InventoryKind::IntegrationTest);
    suite.modules = BTreeMap::from([("gated_module".to_owned(), Some(gate.clone()))]);
    suite.module_feature_gates =
        BTreeMap::from([("gated_module".to_owned(), gated_module("gated_module", gate.clone()))]);
    let mut gated_twice = suite.clone();
    gated_twice.name = "gated_twice".to_owned();
    let classified = |library_gate: Option<FeaturePredicate>, targets: &[&str]| {
        let mut library = fixture_target("fixture", "lib", InventoryKind::Library);
        library.modules = BTreeMap::from([("gated_module".to_owned(), library_gate)]);
        let inventory = fixture_inventory(vec![suite.clone(), library, gated_twice.clone()]);
        let command = [
            &["cargo", "test", "-p", "fixture", "--no-fail-fast"][..],
            targets,
            &["--", "gated_module::case"],
        ]
        .concat();
        cargo_test(&inventory, &catalog_step("fixture.step", None, &command))
            .expect("a cargo test step")
            .map(|test| test.targets)
    };

    // The library builds an ungated `gated_module`, whose tests the filter
    // may select.
    assert_eq!(
        classified(None, &["--lib", "--test", "suite"]),
        Ok(BTreeSet::from([
            ExecutingTarget::Library,
            ExecutingTarget::IntegrationTest("suite".to_owned()),
        ]))
    );
    assert_eq!(
        classified(Some(gate), &["--lib", "--test", "suite"]).unwrap_err().len(),
        1
    );
    assert_eq!(
        classified(None, &["--test", "suite", "--test", "gated_twice"])
            .unwrap_err()
            .len(),
        2
    );
}
