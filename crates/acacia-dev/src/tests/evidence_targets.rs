#[test]
fn libtest_policy_rejects_empty_package_and_target_names() {
    for (package, target, args) in [
        ("", CargoTestTarget::Lib, vec!["test", "-p", "", "--lib"]),
        (
            "alpha-package",
            CargoTestTarget::Bin(""),
            vec!["test", "-p", "alpha-package", "--bin", ""],
        ),
        (
            "alpha-package",
            CargoTestTarget::IntegrationTest(""),
            vec!["test", "-p", "alpha-package", "--test", ""],
        ),
        (
            "alpha-package",
            CargoTestTarget::DocTests(""),
            vec!["test", "-p", "alpha-package", "--doc"],
        ),
    ] {
        let policy = single_libtest_policy(
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(package, target, vec!["alpha::sentinel"], 1),
        );
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_some(),
            "invalid package/target was accepted: package={package:?}, target={target:?}"
        );
    }
}

#[test]
fn libtest_policy_rejects_more_required_names_than_executions() {
    let policy = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        LibtestSuite::new(
            "alpha-package",
            CargoTestTarget::Lib,
            vec!["alpha::first", "alpha::second"],
            1,
        ),
    );
    let error = policy
        .configuration_error("cargo", &["test", "-p", "alpha-package", "--lib"], 0, 0)
        .unwrap();
    assert!(error.contains("requires 2 passing identities"), "{error}");

    let exact_incoherent = single_libtest_policy(
        LibtestSelection::new(Some("alpha::sentinel"), true, false),
        LibtestSuite::new(
            "alpha-package",
            CargoTestTarget::Lib,
            vec!["alpha::sentinel"],
            2,
        ),
    );
    let error = exact_incoherent
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "alpha-package",
                "--lib",
                "alpha::sentinel",
                "--",
                "--exact",
            ],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("execute exactly"), "{error}");

    let filtered_out_sentinel = single_libtest_policy(
        LibtestSelection::new(Some("selected::"), false, false),
        LibtestSuite::new(
            "alpha-package",
            CargoTestTarget::Lib,
            vec!["other::sentinel"],
            1,
        ),
    );
    let error = filtered_out_sentinel
        .configuration_error(
            "cargo",
            &["test", "-p", "alpha-package", "--lib", "selected::"],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("cannot be selected"), "{error}");

    let ignored_only = single_libtest_policy(
        LibtestSelection::new(None, false, true),
        LibtestSuite::new(
            "alpha-package",
            CargoTestTarget::Lib,
            vec!["alpha::selected_ignored_contract"],
            1,
        )
        .with_expected_ignored(vec!["alpha::other_ignored_contract"]),
    );
    let error = ignored_only
        .configuration_error(
            "cargo",
            &["test", "-p", "alpha-package", "--lib", "--", "--ignored"],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("ignored-only"), "{error}");
}

fn dotnet_policy(
    project: &'static str,
    required_tests: Vec<DotnetTestIdentity>,
    expected_executed: usize,
) -> EvidencePolicy {
    EvidencePolicy::dotnet_test(
        DotnetTestCommand::new(project, None, None, Vec::new(), dotnet_trx()),
        required_tests,
        expected_executed,
        Some(PENDING_PASSED_INVENTORY_DIGEST),
    )
}

fn dotnet_trx() -> DotnetTrxArtifact {
    DotnetTrxArtifact::new(
        "target/acacia-dev/dotnet-test-results/test-fixture",
        "target/acacia-dev/dotnet-test-results/test-fixture/results.trx",
    )
}

#[test]
fn dotnet_policy_requires_exact_project_and_detailed_logger() {
    let policy = dotnet_policy(
        "Tests.csproj",
        vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
        1,
    );
    let canonical = [
        "test",
        "Tests.csproj",
        "--nologo",
        "-p:VSTestNoBuild=false",
        "-p:VSTestTestCaseFilter=",
        "--logger",
        "console;verbosity=detailed",
        "--results-directory",
        "target/acacia-dev/dotnet-test-results/test-fixture",
        "--logger",
        "trx;LogFileName=results.trx",
    ];
    assert!(policy
        .configuration_error("dotnet", &canonical, 0, 0)
        .is_none());
    for args in [
        vec![
            "test",
            "Other.csproj",
            "--logger",
            "console;verbosity=detailed",
        ],
        vec!["test", "Tests.csproj"],
        vec![
            "test",
            "Tests.csproj",
            "--logger",
            "console;verbosity=normal",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--logger",
            "console;verbosity=detailed",
            "--logger",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--logger",
            "console;verbosity=detailed",
            "--logger=console;verbosity=normal",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--logger",
            "console;verbosity=detailed",
            "-l",
            "console;verbosity=detailed",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--no-build",
            "--logger",
            "console;verbosity=detailed",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--filter",
            "FullyQualifiedName~Substitute",
            "--logger",
            "console;verbosity=detailed",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--list-tests",
            "--logger",
            "console;verbosity=detailed",
        ],
        vec![
            "test",
            "Tests.csproj",
            "-t",
            "--logger",
            "console;verbosity=detailed",
        ],
    ] {
        assert!(
            policy.configuration_error("dotnet", &args, 0, 0).is_some(),
            "invalid dotnet command was accepted: {args:?}"
        );
    }
    for command in [
        DotnetTestCommand::new(
            "Tests.csproj",
            None,
            None,
            vec!["-p:VSTestNoBuild=true"],
            dotnet_trx(),
        ),
        DotnetTestCommand::new(
            "Tests.csproj",
            Some("FullyQualifiedName~Substitute"),
            None,
            Vec::new(),
            dotnet_trx(),
        ),
        DotnetTestCommand::new(
            "Tests.csproj",
            None,
            Some("target/acacia-dev/substituted"),
            Vec::new(),
            dotnet_trx(),
        ),
    ] {
        let unsafe_args = command.args();
        let unsafe_policy = EvidencePolicy::dotnet_test(
            command,
            vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
            1,
            None,
        );
        assert!(
            unsafe_policy
                .configuration_error("dotnet", &unsafe_args, 0, 0)
                .is_some(),
            "unsafe dotnet command could declare itself as exact: {unsafe_args:?}"
        );
    }
    for project in [
        "C:\\outside\\Tests.csproj",
        "C:Tests.csproj",
        "outside\\Tests.csproj",
        "./Tests.csproj",
        "dotnet//Tests.csproj",
        "dotnet/../Tests.csproj",
    ] {
        let command = DotnetTestCommand::new(project, None, None, Vec::new(), dotnet_trx());
        let args = command.args();
        let policy = EvidencePolicy::dotnet_test(
            command,
            vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
            1,
            None,
        );
        assert!(
            policy.configuration_error("dotnet", &args, 0, 0).is_some(),
            "noncanonical project path could declare itself exact: {project}"
        );
    }

    let filtered = EvidencePolicy::dotnet_test(
        DotnetTestCommand::new(
            "Tests.csproj",
            Some(
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
            ),
            Some("target/acacia-dev/managed-browser-network-contract"),
            vec![
                "-p:AcaciaBrowser=true",
                "-p:AcaciaSkipNativeBuild=true",
                "-p:SkipCargoBuildForTests=true",
            ],
            dotnet_trx(),
        ),
        vec![DotnetTestIdentity::fact(
            "Acacia.Tests.NetworkTests.Browser_Contract",
        )],
        1,
        None,
    );
    let exact = [
        "test",
        "Tests.csproj",
        "--nologo",
        "--artifacts-path",
        "target/acacia-dev/managed-browser-network-contract",
        "--filter",
        "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
        "-p:AcaciaBrowser=true",
        "-p:AcaciaSkipNativeBuild=true",
        "-p:SkipCargoBuildForTests=true",
        "-p:VSTestNoBuild=false",
        "-p:VSTestTestCaseFilter=FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
        "--logger",
        "console;verbosity=detailed",
        "--results-directory",
        "target/acacia-dev/dotnet-test-results/test-fixture",
        "--logger",
        "trx;LogFileName=results.trx",
    ];
    assert!(filtered
        .configuration_error("dotnet", &exact, 0, 0)
        .is_none());
    let unselected_sentinel = EvidencePolicy::dotnet_test(
        DotnetTestCommand::new(
            "Tests.csproj",
            Some(
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
            ),
            Some("target/acacia-dev/managed-browser-network-contract"),
            vec![
                "-p:AcaciaBrowser=true",
                "-p:AcaciaSkipNativeBuild=true",
                "-p:SkipCargoBuildForTests=true",
            ],
            dotnet_trx(),
        ),
        vec![DotnetTestIdentity::fact("Acacia.Tests.UnselectedContract")],
        1,
        None,
    );
    assert!(
        unselected_sentinel
            .configuration_error("dotnet", &exact, 0, 0)
            .is_some(),
        "managed filter accepted a sentinel it cannot execute"
    );
    for args in [
        vec![
            "test",
            "Tests.csproj",
            "--filter=FullyQualifiedName~Acacia.Tests",
            "--logger",
            "console;verbosity=detailed",
        ],
        vec![
            "test",
            "Tests.csproj",
            "--filter",
            "FullyQualifiedName=Acacia.Tests.Contract",
            "--filter",
            "FullyQualifiedName=Acacia.Tests.Contract",
            "--logger",
            "console;verbosity=detailed",
        ],
    ] {
        assert!(
            filtered
                .configuration_error("dotnet", &args, 0, 0)
                .is_some(),
            "unreviewed dotnet filter was accepted: {args:?}"
        );
    }
}

#[test]
fn dotnet_policy_rejects_invalid_identity_ledgers() {
    let command = [
        "test",
        "Tests.csproj",
        "--nologo",
        "-p:VSTestNoBuild=false",
        "-p:VSTestTestCaseFilter=",
        "--logger",
        "console;verbosity=detailed",
        "--results-directory",
        "target/acacia-dev/dotnet-test-results/test-fixture",
        "--logger",
        "trx;LogFileName=results.trx",
    ];
    let invalid = [
        dotnet_policy(
            "",
            vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
            1,
        ),
        dotnet_policy("Tests.csproj", Vec::new(), 1),
        dotnet_policy("Tests.csproj", vec![DotnetTestIdentity::fact("")], 1),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::fact("Contract")],
            1,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::fact("Acacia.Tests.Contract(case)")],
            1,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::fact("Acacia.Tests.Bad Contract")],
            1,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::theory(
                "Acacia.Tests.Contract",
                Vec::new(),
            )],
            1,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![
                DotnetTestIdentity::fact("Acacia.Tests.Contract"),
                DotnetTestIdentity::fact("Acacia.Tests.Contract"),
            ],
            2,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
            0,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::theory(
                "Acacia.Tests.Contract",
                vec![
                    "Acacia.Tests.Contract(case: 1)",
                    "Acacia.Tests.Contract(case: 2)",
                ],
            )],
            1,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::theory(
                "Acacia.Tests.Contract",
                vec![
                    "Acacia.Tests.Contract(case: 1)",
                    "Acacia.Tests.Contract(case: 1)",
                ],
            )],
            2,
        ),
        dotnet_policy(
            "Tests.csproj",
            vec![DotnetTestIdentity::theory(
                "Acacia.Tests.Contract",
                vec!["Acacia.Tests.Substitute(case: 1)"],
            )],
            1,
        ),
    ];
    for policy in invalid {
        assert!(
            policy
                .configuration_error("dotnet", &command, 0, 0)
                .is_some(),
            "invalid dotnet policy was accepted: {policy:?}"
        );
    }
}

#[test]
fn cargo_selectors_accept_supported_compact_spellings_but_reject_extras() {
    let policy = single_libtest_policy(
        LibtestSelection::new(None, false, false),
        LibtestSuite::new(
            "alpha-package",
            CargoTestTarget::IntegrationTest("contract"),
            vec!["alpha::sentinel"],
            1,
        ),
    );
    for args in [
        vec!["test", "--package=alpha-package", "--test=contract"],
        vec!["test", "-palpha-package", "--test=contract"],
    ] {
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_none(),
            "supported compact selector was rejected: {args:?}"
        );
    }
    for args in [
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--test=substituted",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--bin=extra",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--example=extra",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--bench=extra",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--all-targets=true",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--no-run",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--",
            "--bench",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--test",
            "contract",
            "--",
            "--exclude-should-panic",
        ],
    ] {
        assert!(
            policy.configuration_error("cargo", &args, 0, 0).is_some(),
            "additional selector was ignored: {args:?}"
        );
    }

    let multi_suite = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::Lib,
                vec!["alpha::sentinel"],
                1,
            ),
            LibtestSuite::new(
                "alpha-package",
                CargoTestTarget::IntegrationTest("contract"),
                vec!["contract::sentinel"],
                1,
            ),
        ],
    );
    for args in [
        vec!["test", "-p", "alpha-package", "--example=extra"],
        vec!["test", "-p", "alpha-package", "--bench=extra"],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--manifest-path=elsewhere/Cargo.toml",
            "--lib",
            "--test",
            "contract",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--target=x86_64-unknown-linux-gnu",
            "--lib",
            "--test",
            "contract",
        ],
        vec![
            "test",
            "-p",
            "alpha-package",
            "--config",
            "build.target=\"x86_64-unknown-linux-gnu\"",
        ],
        vec!["test", "-p", "alpha-package", "-C", "elsewhere"],
        vec![
            "test",
            "--workspace",
            "-p",
            "alpha-package",
            "--lib",
            "--test",
            "contract",
        ],
    ] {
        assert!(
            multi_suite
                .configuration_error("cargo", &args, 0, 0)
                .is_some(),
            "unmodeled Cargo selection was accepted: {args:?}"
        );
    }
}
