#[test]
fn host_specific_libtest_expectations_emit_applicability() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::for_hosts(
            "fixture-package",
            CargoTestTarget::Lib,
            HostExpectations::unix(
                ()
                    ,
                (),
            ),
        )],
    );
    assert!(
        policy
            .configuration_error(
                "cargo",
                &["test", "-p", "fixture-package", "--lib"],
                0,
                0,
            )
            .is_none()
    );

    let json = policy.to_json();
    assert_eq!(
        json["requiredSuites"][0]["expectations"]["aarch64-apple-darwin"]["applicable"],
        true
    );
    assert_eq!(
        json["requiredSuites"][0]["expectations"]["x86_64-unknown-linux-gnu"]["applicable"],
        true
    );
    assert_eq!(
        json["requiredSuites"][0]["expectations"]["x86_64-pc-windows-msvc"]["applicable"],
        false
    );
}

#[test]
fn package_wide_selection_allows_multiple_exact_targets() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::Lib
            )
            ,
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract")
            )
            ,
        ],
    );

    assert!(
        policy
            .configuration_error("cargo", &["test", "-p", "fixture-package"], 0, 0)
            .is_none(),
        "package-wide execution must accept its exact target set"
    );
}

#[test]
fn host_expectations_reject_mixed_or_empty_applicability() {
    let mixed = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::Lib),
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract"))
            .unix_only(),
        ],
    );
    let error = mixed
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "fixture-package",
                "--lib",
                "--test",
                "contract",
            ],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("x86_64-pc-windows-msvc"), "{error}");
    assert!(error.contains("mixes applicable"), "{error}");

    let nowhere = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::for_hosts(
            "fixture-package",
            CargoTestTarget::Lib,
            HostExpectations {
                macos_aarch64: None,
                linux_x86_64: None,
                windows_x86_64: None,
            },
        )],
    );
    let error = nowhere
        .configuration_error(
            "cargo",
            &["test", "-p", "fixture-package", "--lib"],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("at least one modeled desktop host"), "{error}");
}
