fn two_package_libtest_policy() -> EvidencePolicy {
    EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::Lib,
                vec!["alpha::sentinel"]
            )
            .with_passed_inventory(vec!["alpha::sentinel"]),
            LibtestSuite::new(
                "beta-package",
                CargoTestTarget::Lib,
                vec!["beta::sentinel"]
            )
            .with_passed_inventory(vec!["beta::sentinel"]),
        ],
    )
}

fn two_package_libtest_output() -> &'static str {
    "running 1 test\n\
     test alpha::sentinel ... ok\n\
     test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
     running 1 test\n\
     test beta::sentinel ... ok\n\
     test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
}

fn two_package_announcements() -> &'static str {
    "Running unittests src/lib.rs (target/debug/deps/alpha_package-aaaaaaaa)\n\
     Running unittests src/lib.rs (target/debug/deps/beta_package-bbbbbbbb)\n"
}

#[test]
fn multi_package_libtest_evidence_binds_each_suite_to_its_package_runner() {
    let detail = two_package_libtest_policy()
        .qualify(
            Some(two_package_libtest_output()),
            Some(two_package_announcements()),
            0,
            0,
        )
        .unwrap();

    assert!(detail.contains("2 executed tests"), "{detail}");
    assert!(detail.contains("2 libtest suites"), "{detail}");
}

#[test]
fn multi_package_libtest_evidence_rejects_a_substituted_package_runner() {
    let announcements = "Running unittests src/lib.rs (target/debug/deps/alpha_package-aaaaaaaa)\n\
         Running unittests src/lib.rs (target/debug/deps/gamma_package-bbbbbbbb)\n";
    let error = two_package_libtest_policy()
        .qualify(
            Some(two_package_libtest_output()),
            Some(announcements),
            0,
            0,
        )
        .unwrap_err();

    assert!(error.contains("target identity mismatch"), "{error}");
}

#[test]
fn libtest_policy_requires_the_exact_command_package() {
    let policy = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        selection_suite(),
    );
    let error = policy
        .configuration_error("cargo", &["test", "-p", "beta-package", "--lib"], 0, 0)
        .unwrap();
    assert!(error.contains("do not exactly match"), "{error}");
}

#[test]
fn multi_package_libtest_policy_rejects_even_shared_lib_targets_without_package_ids() {
    let policy = two_package_libtest_policy();
    let error = policy
        .configuration_error(
            "cargo",
            &["test", "-p", "alpha-package", "-p", "beta-package", "--lib",],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("does not identify each target's package"), "{error}");
}

fn single_libtest_policy(selection: LibtestSelection, suite: LibtestSuite) -> EvidencePolicy {
    EvidencePolicy::libtest(selection, vec![suite])
}

fn selection_suite() -> LibtestSuite {
    LibtestSuite::new(
        "alpha-package",
        CargoTestTarget::Lib,
        vec!["alpha::sentinel"]
    )
    .with_passed_inventory(vec!["alpha::sentinel"])
}

#[test]
fn libtest_policy_binds_filters_before_and_after_the_harness_separator() {
    for args in [
        vec!["test", "-p", "alpha-package", "--lib", "alpha::sentinel"],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "alpha::sentinel",
        ],
    ] {
        let policy = single_libtest_policy(
            LibtestSelection::new(Some("alpha::sentinel"), false, false),
            selection_suite(),
        );
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_none(),
            "valid command selection was rejected: {args:?}"
        );
    }
}

#[test]
fn libtest_policy_binds_exact_and_ignored_only_selection() {
    let policy = single_libtest_policy(
        LibtestSelection::new(Some("alpha::sentinel"), true, true),
        selection_suite(),
    );
    assert!(policy
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "--lib",
                "--",
                "alpha::sentinel",
                "--exact",
                "--ignored",
            ],
            0,
            0,
        )
        .is_none());

    let include_ignored = single_libtest_policy(
        LibtestSelection::new(None, false, false).with_include_ignored(true),
        selection_suite(),
    );
    assert!(include_ignored
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "--lib",
                "--",
                "--include-ignored",
            ],
            0,
            0,
        )
        .is_none());
    let invalid_ignored_ledger = single_libtest_policy(
        LibtestSelection::new(None, false, false).with_include_ignored(true),
        selection_suite().with_expected_ignored(vec!["alpha::manual"]),
    );
    let error = invalid_ignored_ledger
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "--lib",
                "--",
                "--include-ignored",
            ],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("cannot declare"), "{error}");
    let error = include_ignored
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "--lib",
                "--",
                "--ignored",
                "--include-ignored",
            ],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("cannot combine"), "{error}");

    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "alpha::sentinel",
            "--ignored",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "alpha::sentinel",
            "--exact",
        ],
    ] {
        let error = policy.configuration_error("cargo", &args, 0, 0).unwrap();
        assert!(error.contains("does not exactly match"), "{error}");
    }

    let exact_without_identity =
        single_libtest_policy(LibtestSelection::new(None, true, false), selection_suite());
    let error = exact_without_identity
        .configuration_error(
            "cargo",
            &["test", "-p", "alpha-package", "--lib", "--", "--exact"],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("policy filter or skip ledger"), "{error}");
}

#[test]
fn libtest_policy_rejects_unmodeled_or_duplicated_selection() {
    let unselected =
        single_libtest_policy(LibtestSelection::new(None, false, false), selection_suite());
    for args in [
        vec!["test", "-p", "alpha-package", "--lib", "alpha::unmodeled"],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--include-ignored",
        ],
    ] {
        assert!(
            unselected
                .configuration_error("cargo", &args, 0, 0)
                .is_some(),
            "unmodeled command selection qualified: {args:?}"
        );
    }

    let exact = single_libtest_policy(
        LibtestSelection::new(Some("alpha::sentinel"), true, false),
        selection_suite(),
    );
    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "alpha::sentinel",
            "--",
            "--exact",
            "--exact",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "alpha::sentinel",
            "--",
            "alpha::sentinel",
            "--exact",
        ],
    ] {
        let error = exact.configuration_error("cargo", &args, 0, 0).unwrap();
        assert!(error.contains("duplicate"), "{error}");
    }

    let ignored =
        single_libtest_policy(LibtestSelection::new(None, false, true), selection_suite());
    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--ignored",
            "--ignored",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--ignored",
            "--",
        ],
    ] {
        let error = ignored.configuration_error("cargo", &args, 0, 0).unwrap();
        assert!(error.contains("duplicate"), "{error}");
    }

    for args in [
        vec!["test", "-p", "alpha-package", "--lib", "--exact"],
        vec!["test", "-p", "alpha-package", "--lib", "--ignored"],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--include-ignored",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--skip=alpha::sentinel",
        ],
    ] {
        let error = unselected
            .configuration_error("cargo", &args, 0, 0)
            .unwrap();
        assert!(error.contains("must appear after `--`"), "{error}");
    }
}

#[test]
fn libtest_policy_binds_declared_skip_names_exactly() {
    let skipped = "alpha::requires_real_hardware";
    let non_exact = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        selection_suite().with_expected_skipped(vec![skipped]),
    );
    let error = non_exact
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "--lib",
                "--",
                "--skip",
                skipped,
            ],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("require exact matching"), "{error}");

    let policy = single_libtest_policy(
        LibtestSelection::new(None, true, false),
        selection_suite().with_expected_skipped(vec![skipped]),
    );
    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--skip",
            skipped,
            "--exact",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--skip=alpha::requires_real_hardware",
            "--exact",
        ],
    ] {
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_none(),
            "declared skip was rejected: {args:?}"
        );
    }

    for args in [
        vec!["test", "-p", "alpha-package", "--lib", "--", "--exact"],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--skip",
            "alpha::substituted",
            "--exact",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--",
            "--skip",
            skipped,
            "--skip",
            skipped,
            "--exact",
        ],
    ] {
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_some(),
            "incorrect skip selection qualified: {args:?}"
        );
    }

    for selection in [
        LibtestSelection::new(Some("alpha::sentinel"), true, false),
        LibtestSelection::new(None, true, true),
    ] {
        let policy = single_libtest_policy(
            selection,
            selection_suite().with_expected_skipped(vec![skipped]),
        );
        let error = policy
            .configuration_error(
                "cargo",
                &[
                    "test",
                    "-p",
                    "alpha-package",
                    "--lib",
                    "--",
                    "--skip",
                    skipped,
                    "--exact",
                    selection.filter.unwrap_or("--ignored"),
                ],
                0,
                0,
            )
            .unwrap();
        assert!(error.contains("skip ledgers require"), "{error}");
    }
}

#[test]
fn broad_libtest_evidence_requires_the_exact_filtered_skip_count() {
    let skipped = "alpha::requires_real_hardware";
    let policy = single_libtest_policy(
        LibtestSelection::new(None, true, false),
        selection_suite().with_expected_skipped(vec![skipped]),
    );
    let output = |filtered| {
        format!(
            "running 1 test\n\
             test alpha::sentinel ... ok\n\
             test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; {filtered} filtered out; finished in 0.00s\n"
        )
    };
    assert!(policy
        .qualify(
            Some(&output(1)),
            Some("Running unittests src/lib.rs (target/debug/deps/alpha_package-aaaaaaaa)\n"),
            0,
            0,
        )
        .is_ok());
    for filtered in [0, 2] {
        let error = policy
            .qualify(
                Some(&output(filtered)),
                Some("Running unittests src/lib.rs (target/debug/deps/alpha_package-aaaaaaaa)\n"),
                0,
                0,
            )
            .unwrap_err();
        assert!(error.contains("filtered out"), "{error}");
        assert!(error.contains("exactly 1"), "{error}");
    }
}

#[test]
fn libtest_evidence_requires_the_exact_ignored_name_ledger() {
    let ignored = "alpha::manual_contract";
    let policy = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        selection_suite().with_expected_ignored(vec![ignored]),
    );
    let output = |name| {
        format!(
            "running 2 tests\n\
             test alpha::sentinel ... ok\n\
             test {name} ... ignored\n\
             test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
        )
    };
    let announcement = "Running unittests src/lib.rs (target/debug/deps/alpha_package-aaaaaaaa)\n";
    assert!(policy
        .qualify(Some(&output(ignored)), Some(announcement), 0, 0)
        .is_ok());

    let error = policy
        .qualify(
            Some(&output("alpha::substituted_manual_contract")),
            Some(announcement),
            0,
            0,
        )
        .unwrap_err();
    assert!(error.contains("ignored tests"), "{error}");
    assert!(error.contains("expected exactly"), "{error}");
}

#[test]
fn libtest_policy_rejects_invalid_suite_ledgers() {
    for suite in [
        selection_suite().with_expected_ignored(vec!["alpha::manual", "alpha::manual"]),
        selection_suite().with_expected_skipped(vec!["alpha::skip", "alpha::skip"]),
        selection_suite().with_expected_ignored(vec!["alpha::sentinel"]),
        selection_suite()
            .with_expected_ignored(vec!["alpha::both"])
            .with_expected_skipped(vec!["alpha::both"]),
    ] {
        let policy = single_libtest_policy(LibtestSelection::new(None, false, false), suite);
        assert!(policy
            .configuration_error("cargo", &["test", "-p", "alpha-package", "--lib"], 0, 0,)
            .is_some());
    }
}

#[test]
fn every_executing_suite_requires_a_named_sentinel() {
    let policy = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        LibtestSuite::new("alpha-package", CargoTestTarget::Lib, Vec::new())
            .with_passed_inventory(vec!["alpha::sentinel"]),
    );
    let error = policy
        .configuration_error("cargo", &["test", "-p", "alpha-package", "--lib"], 0, 0)
        .unwrap();
    assert!(error.contains("executing libtest suite"), "{error}");
    assert!(error.contains("named sentinel"), "{error}");
}
#[test]
fn multi_package_evidence_rejects_integration_targets_that_cargo_cannot_attribute() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::IntegrationTest("alpha-contract"),
                vec!["alpha::sentinel"]
            )
            .with_passed_inventory(vec!["alpha::sentinel"]),
            LibtestSuite::new(
                "beta-package",
                CargoTestTarget::IntegrationTest("beta-contract"),
                vec!["beta::sentinel"]
            )
            .with_passed_inventory(vec!["beta::sentinel"]),
        ],
    );
    let error = policy
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "-p",
                "beta-package",
                "--test",
                "alpha-contract",
                "--test",
                "beta-contract",
            ],
            0,
            0,
        )
        .expect("integration targets cannot be attributed to packages");
    assert!(error.contains("multi-package libtest evidence"), "{error}");
    assert!(
        error.contains("does not identify each target's package"),
        "{error}"
    );

    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "-p",
            "beta-package",
            "--tests",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "-p",
            "beta-package",
            "--test",
            "substituted",
        ],
    ] {
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_some(),
            "non-exact multi-package selector was accepted: {args:?}"
        );
    }
}
