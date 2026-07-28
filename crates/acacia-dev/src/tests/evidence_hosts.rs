#[test]
fn host_specific_libtest_outcomes_emit_every_applicable_inventory() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::for_hosts(
            "fixture-package",
            CargoTestTarget::Lib,
            HostExpectations::unix(
                LibtestOutcome::new(vec!["mac-arm::sentinel"], 1),
                LibtestOutcome::new(vec!["linux::sentinel"], 3).with_passed_inventory_digest(
                    "1111111111111111111111111111111111111111111111111111111111111111",
                ),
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
        json["requiredSuites"][0]["expectations"]["aarch64-apple-darwin"]["outcome"]
            ["expectedExecuted"],
        1
    );
    assert_eq!(
        json["requiredSuites"][0]["expectations"]["x86_64-unknown-linux-gnu"]["outcome"]
            ["expectedExecuted"],
        3
    );
    assert_eq!(
        json["requiredSuites"][0]["expectations"]["x86_64-pc-windows-msvc"]["applicable"],
        false
    );
}

#[test]
fn every_applicable_host_outcome_must_have_a_valid_sentinel_ledger() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::for_hosts(
            "fixture-package",
            CargoTestTarget::Lib,
            HostExpectations::new(
                LibtestOutcome::new(vec!["mac-arm::sentinel"], 1),
                LibtestOutcome::new(Vec::new(), 1),
                LibtestOutcome::new(vec!["windows::sentinel"], 1),
            ),
        )],
    );
    let error = policy
        .configuration_error(
            "cargo",
            &["test", "-p", "fixture-package", "--lib"],
            0,
            0,
        )
        .unwrap();
    assert!(error.contains("x86_64-unknown-linux-gnu"), "{error}");
    assert!(error.contains("named sentinel"), "{error}");

    let mixed = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::Lib,
                vec!["lib::sentinel"],
                1,
            ),
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract"),
                vec!["contract::sentinel"],
                1,
            )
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
