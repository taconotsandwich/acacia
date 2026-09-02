fn requirement_report(outcome: StepOutcome, optional_capability: bool) -> StepReport {
    StepReport {
        id: "test.missing-platform".to_string(),
        name: "missing platform".to_string(),
        command: vec!["probe".to_string()],
        evidence_policy: "required-capability".to_string(),
        optional_capability,
        evidence: None,
        duration: Duration::from_millis(1),
        outcome,
        stdout_log: None,
        stderr_log: None,
    }
}

#[test]
fn only_all_available_tolerates_unavailable_requirements() {
    let report = requirement_report(
        StepOutcome::Unavailable("not on this host".to_string()),
        false,
    );

    let tier = VerifyTier::AllAvailable;
    let summary = VerifySummary {
        tier,
        mode: VerifyMode::Check,
        duration: Duration::from_millis(1),
        log_dir: PathBuf::from("target/test"),
        reports: vec![report],
    };
    assert!(
        summary.passed(),
        "{tier:?} should tolerate unavailable requirements"
    );
}

#[test]
fn focused_and_platform_tiers_require_their_host_requirements() {
    let report = requirement_report(
        StepOutcome::Unavailable("not on this host".to_string()),
        false,
    );

    for tier in [
        VerifyTier::Dogfood,
        VerifyTier::PackedPlayer,
        VerifyTier::Mac,
        VerifyTier::Linux,
        VerifyTier::Windows,
    ] {
        let summary = VerifySummary {
            tier,
            mode: VerifyMode::Check,
            duration: Duration::from_millis(1),
            log_dir: PathBuf::from("target/test"),
            reports: vec![report.clone()],
        };
        assert!(
            !summary.passed(),
            "{tier:?} must require every host requirement"
        );
    }
}

#[test]
fn unavailable_optional_capability_does_not_block_platform_tier() {
    let report = requirement_report(
        StepOutcome::Unavailable("target device is not configured".to_string()),
        true,
    );

    assert!(!report.blocks_success(VerifyTier::Mac));
}

#[test]
fn unavailable_required_capability_still_blocks_platform_tier() {
    let report = requirement_report(
        StepOutcome::Unavailable("required device is not configured".to_string()),
        false,
    );

    assert!(report.blocks_success(VerifyTier::Mac));
}

#[test]
fn failed_optional_capability_still_blocks_platform_tier() {
    let report = requirement_report(
        StepOutcome::Failed("target-device configuration is invalid".to_string()),
        true,
    );

    assert!(report.blocks_success(VerifyTier::Mac));
}
