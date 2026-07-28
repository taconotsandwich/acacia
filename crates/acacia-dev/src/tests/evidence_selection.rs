#[test]
fn integration_and_doctest_policies_bind_the_sole_command_package() {
    for (target, target_args) in [
        (
            CargoTestTarget::IntegrationTest("contract"),
            vec!["--test", "contract"],
        ),
        (CargoTestTarget::DocTests("alpha_package"), vec!["--doc"]),
    ] {
        let policy = single_libtest_policy(
            LibtestSelection::new(None, false, false),
            LibtestSuite::new("alpha-package", target, vec!["alpha::sentinel"], 1),
        );
        let mut args = vec!["test", "-p", "alpha-package"];
        args.extend(target_args.iter().copied());
        assert!(policy.configuration_error("cargo", &args, 0, 0).is_none());

        args[2] = "substituted-package";
        let error = policy.configuration_error("cargo", &args, 0, 0).unwrap();
        assert!(error.contains("do not exactly match"), "{error}");
    }

    let package_wide = single_libtest_policy(
        LibtestSelection::new(None, false, false).with_package_wide(true),
        LibtestSuite::new(
            "bin-only-package",
            CargoTestTarget::Bin("bin-only-package"),
            vec!["tests::sentinel"],
            1,
        ),
    );
    assert!(
        package_wide
            .configuration_error("cargo", &["test", "-p", "bin-only-package"], 0, 0)
            .is_none(),
        "one announced suite must not erase a reviewed package-wide discovery boundary"
    );
    let error = package_wide
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "bin-only-package",
                "--bin",
                "bin-only-package",
            ],
            0,
            0,
        )
        .expect("an explicit target selector must violate package-wide policy");
    assert!(error.contains("package-wide policy"), "{error}");
}

#[test]
fn harness_option_values_cannot_impersonate_test_filters() {
    for (filter, sentinel, harness_args, expected_error) in [
        (
            "evidence.log",
            "alpha::evidence.log",
            vec!["--logfile", "evidence.log"],
            "unmodeled harness output mode",
        ),
        (
            "42",
            "alpha::case_42",
            vec!["--shuffle-seed", "42"],
            "does not exactly match policy",
        ),
        (
            "unstable-options",
            "alpha::unstable-options",
            vec!["-Z", "unstable-options"],
            "unmodeled harness output mode",
        ),
    ] {
        let policy = single_libtest_policy(
            LibtestSelection::new(Some(filter), false, false),
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::Lib,
                vec![sentinel],
                1,
            ),
        );
        let mut args = vec!["test", "-p", "alpha-package", "--lib", "--"];
        args.extend(harness_args);
        let error = policy
            .configuration_error("cargo", &args, 0, 0)
            .expect("a harness option value must not satisfy the filter contract");
        assert!(error.contains(expected_error), "{error}");
    }
}

#[test]
fn libtest_evidence_rejects_external_lockfile_overrides() {
    let policy = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        LibtestSuite::new(
            "alpha-package",
            CargoTestTarget::Lib,
            vec!["alpha::sentinel"],
            1,
        ),
    );
    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--lockfile-path",
            "../outside/Cargo.lock",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--lib",
            "--lockfile-path=../outside/Cargo.lock",
        ],
    ] {
        let error = policy.configuration_error("cargo", &args, 0, 0).unwrap();
        assert!(error.contains("--lockfile-path"), "{error}");
    }
}
