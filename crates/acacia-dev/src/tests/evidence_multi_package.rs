fn two_package_libtest_policy() -> EvidencePolicy {
    EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::Lib)
            ,
            LibtestSuite::new(
                "beta-package",
                CargoTestTarget::Lib)
            ,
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
        CargoTestTarget::Lib)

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
    assert!(error.contains("policy filter"), "{error}");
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
fn multi_package_evidence_rejects_integration_targets_that_cargo_cannot_attribute() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::IntegrationTest("alpha-contract"))
            ,
            LibtestSuite::new(
                "beta-package",
                CargoTestTarget::IntegrationTest("beta-contract"))
            ,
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
