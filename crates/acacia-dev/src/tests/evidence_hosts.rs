#[test]
fn host_specific_libtest_outcomes_emit_every_applicable_inventory() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::for_hosts(
            "fixture-package",
            CargoTestTarget::Lib,
            HostExpectations::unix(
                LibtestOutcome::new(vec!["mac-arm::sentinel"])
                    .with_passed_inventory(vec!["mac-arm::sentinel"]),
                LibtestOutcome::new(vec!["linux::sentinel"]).with_passed_inventory(vec![
                    "linux::first",
                    "linux::second",
                    "linux::sentinel",
                ]),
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
fn empty_recorded_inventory_allows_first_recording() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::Lib,
                vec!["lib::sentinel"],
            )
            .with_passed_inventory(Vec::new()),
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract"),
                vec!["contract::sentinel"],
            )
            .with_passed_inventory(vec!["contract::sentinel"]),
        ],
    );

    assert!(
        policy
            .configuration_error("cargo", &["test", "-p", "fixture-package"], 0, 0)
            .is_none(),
        "an empty inventory must not block the execution that records it"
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
                LibtestOutcome::new(vec!["mac-arm::sentinel"])
                    .with_passed_inventory(vec!["mac-arm::sentinel"]),
                LibtestOutcome::new(Vec::new())
                    .with_passed_inventory(vec!["linux::passing"]),
                LibtestOutcome::new(vec!["windows::sentinel"])
                    .with_passed_inventory(vec!["windows::sentinel"]),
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
                vec!["lib::sentinel"]
            ),
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract"),
                vec!["contract::sentinel"]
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
