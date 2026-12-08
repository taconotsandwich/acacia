use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, OracleClass, OracleId, OracleIndependence, RequirementCriticality,
    RequirementId,
};

use crate::{CapabilityPreflightStatus, ScenarioCapability, contract::runner_capability};

use super::{
    super::{
        super::{
            capability::{WireCapabilityDecision, WireCapabilityFacts, WireCapabilityResult, WireGpuDeviceClass},
            failure::WireScenarioFailure,
            fixture::{WireArtifact, WireFixture, WireFixtureSourceKind},
            observation::{
                WireExpectedValueAuthority, WireObservationContract, WireObservationExpectation,
                WireObservationRequirement, WireObservationUnit, WireObservationValue, WireObservationValueKind,
                WireObservationVerdict, WireValidatedObservation,
            },
            scalar::{
                WireAdapter, WireAutomationMode, WireBytes, WireCapability, WireDeclaredClock, WireDeclaredRandomness,
                WireDuration, WireEnvironment, WirePlatformTarget, WireReviewStatus, WireTarget,
            },
        },
        WireDeclaredControls, WireExecutionIdentity, WireScenarioAuthority, WireScenarioBody, WireScenarioExecution,
        WireScenarioMetadata, WireScenarioOutcome,
        teardown::{WireTeardown, WireTeardownFailure, WireTeardownNotStartedReason, WireTeardownPhase},
    },
    authority,
    correlation::{
        validate_capability_failures, validate_fixture_failures, validate_observation_failures,
        validate_teardown_failures,
    },
    platform::{validate_capabilities, validate_declared_adapter_inventory, validate_platform_binding},
    require_all_capabilities_available, require_caught_control_outcomes, require_exact_passed_observations,
    require_no_red_observations, validate_artifacts, validate_failed_terminal,
};

fn decision(status: CapabilityPreflightStatus) -> WireCapabilityDecision {
    let requirement = runner_capability(ScenarioCapability::Gpu);
    let result = match status {
        CapabilityPreflightStatus::Available => WireCapabilityResult::Available {
            probe_id: "gpu.test-probe".to_owned(),
            facts: WireCapabilityFacts::Gpu {
                backend_id: 1,
                backend_name: "test-backend".to_owned(),
                adapter_backend_index: 0,
                adapter_name: "test-adapter".to_owned(),
                device_class: WireGpuDeviceClass::Discrete,
                vendor_id: None,
                device_id: None,
                driver: None,
                selection_attempt_count: 1,
            },
        },
        CapabilityPreflightStatus::Unavailable => WireCapabilityResult::Unavailable {
            reason: super::super::super::capability::WireCapabilityReason::ProbeUnavailable {
                probe_id: "gpu.test-probe".to_owned(),
                reason: "not installed".to_owned(),
            },
        },
        CapabilityPreflightStatus::Failed => WireCapabilityResult::Failed {
            reason: super::super::super::capability::WireCapabilityReason::ProbeFailed {
                probe_id: "gpu.test-probe".to_owned(),
                reason: "probe crashed".to_owned(),
            },
        },
    };
    WireCapabilityDecision {
        capability: WireCapability::Gpu,
        environment_variable: requirement.environment_variable.to_owned(),
        required_value: requirement.required_value.to_owned(),
        result,
    }
}

fn target_device_decision(target: WirePlatformTarget) -> WireCapabilityDecision {
    let requirement = runner_capability(ScenarioCapability::TargetDevice);
    WireCapabilityDecision {
        capability: WireCapability::TargetDevice,
        environment_variable: requirement.environment_variable.to_owned(),
        required_value: requirement.required_value.to_owned(),
        result: WireCapabilityResult::Available {
            probe_id: "target-device.test-probe".to_owned(),
            facts: WireCapabilityFacts::TargetDevice {
                target,
                runner: "test-runner".to_owned(),
                device_id: "test-device".to_owned(),
            },
        },
    }
}

fn observation(id: &str, verdict: WireObservationVerdict) -> WireValidatedObservation {
    WireValidatedObservation {
        contract: WireObservationContract {
            observation_id: id.to_owned(),
            requirement: WireObservationRequirement::Required,
            unit: WireObservationUnit::Unitless,
            value_kind: WireObservationValueKind::Bool,
            expectation: WireObservationExpectation::Exact {
                expected: WireObservationValue::Bool(true),
            },
            authority: Some(WireExpectedValueAuthority::ReviewedLiteral {
                source_digest: EvidenceDigest::from_bytes(b"reviewed literal"),
            }),
        },
        actual: WireObservationValue::Bool(true),
        verdict,
    }
}

fn authority_parts() -> (WireScenarioMetadata, WireDeclaredControls, WireScenarioAuthority) {
    let metadata = WireScenarioMetadata {
        execution: WireExecutionIdentity {
            scenario_id: "scenario.wire-validation".to_owned(),
            case_id: None,
        },
        case_row_ordinal: None,
        reviewed_source_path: "tests/features/wire.feature".to_owned(),
        source_line: 1,
        feature: "Wire validation".to_owned(),
        scenario: "Authority is bound".to_owned(),
        requirement_id: RequirementId::parse("acceptance.wire.authority").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::StructuralInspection,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        automation: WireAutomationMode::Automated,
        environment: WireEnvironment::Headless,
        platform_target: None,
    };
    let controls = WireDeclaredControls {
        clock: WireDeclaredClock::None,
        randomness: WireDeclaredRandomness::None,
        adapters: vec![WireAdapter::RuntimePlay],
        capabilities: Vec::new(),
    };
    let mut authority = WireScenarioAuthority {
        evidence_id: EvidenceDefinitionId::parse("acceptance.wire-authority-validation").unwrap(),
        oracle_id: OracleId::parse("wire.authority-oracle").unwrap(),
        oracle_observation_ids: vec!["observation.authority".to_owned()],
        negative_control_ids: Vec::new(),
        catalog_digest: EvidenceDigest::from_bytes(b"catalog"),
        policy_digest: EvidenceDigest::from_bytes(b"policy"),
        review_status: WireReviewStatus::Approved,
        reviewed_source_digest: EvidenceDigest::from_bytes(b"source"),
        feature_corpus_digest: EvidenceDigest::from_bytes(b"corpus"),
        fixture_inventory_digest: EvidenceDigest::from_bytes(b"fixtures"),
        authority_digest: EvidenceDigest::from_bytes(b"placeholder"),
    };
    authority.authority_digest = authority::expected_digest(&metadata, &controls, &authority);
    (metadata, controls, authority)
}

fn not_started(
    reason: WireTeardownNotStartedReason,
    decision: WireCapabilityDecision,
    failures: Vec<WireScenarioFailure>,
) -> WireScenarioExecution {
    let capability_decisions = vec![decision];
    WireScenarioExecution {
        installed_adapters: Vec::new(),
        capability_decisions: capability_decisions.clone(),
        raw_observations: Vec::new(),
        validated_observations: Vec::new(),
        artifacts: Vec::new(),
        negative_controls: Vec::new(),
        failures,
        skips: Vec::new(),
        attempt: 0,
        duration: WireDuration {
            seconds: 0,
            nanoseconds: 0,
        },
        teardown: WireTeardown::NotStarted {
            reason,
            capability_decisions,
        },
        outcome: WireScenarioOutcome::Failed,
    }
}

#[test]
fn capability_failed_reason_requires_a_failed_decision() {
    let execution = not_started(
        WireTeardownNotStartedReason::CapabilityFailed,
        decision(CapabilityPreflightStatus::Available),
        Vec::new(),
    );

    assert!(
        validate_failed_terminal(&execution)
            .unwrap_err()
            .contains("no failed capability decision")
    );
}

#[test]
fn harness_failed_reason_requires_a_harness_contract_failure() {
    let execution = not_started(
        WireTeardownNotStartedReason::HarnessFailed,
        decision(CapabilityPreflightStatus::Available),
        Vec::new(),
    );

    assert!(
        validate_failed_terminal(&execution)
            .unwrap_err()
            .contains("no harness-contract failure")
    );
}

#[test]
fn started_execution_rejects_unavailable_preflight() {
    let execution = not_started(
        WireTeardownNotStartedReason::CapabilityUnavailable,
        decision(CapabilityPreflightStatus::Unavailable),
        Vec::new(),
    );

    assert!(require_all_capabilities_available(&execution).is_err());
}

#[test]
fn passed_requires_every_declared_oracle_observation() {
    let observations = vec![observation("observation.primary", WireObservationVerdict::Match)];
    let error = require_exact_passed_observations(
        &["observation.primary".to_owned(), "observation.secondary".to_owned()],
        &observations,
    )
    .unwrap_err();

    assert!(error.contains("observation.secondary"));
    assert!(error.contains("exactly once"));
}

#[test]
fn passed_rejects_a_mismatching_non_oracle_observation() {
    let observations = vec![
        observation("observation.primary", WireObservationVerdict::Match),
        observation("observation.supplemental", WireObservationVerdict::Mismatch),
    ];

    assert!(
        require_exact_passed_observations(&["observation.primary".to_owned()], &observations,)
            .unwrap_err()
            .contains("mismatching typed observation")
    );
}

#[test]
fn skipped_rejects_mismatching_observations() {
    let observations = vec![observation("observation.partial", WireObservationVerdict::Mismatch)];

    assert!(
        require_no_red_observations(&observations, "skipped scenario")
            .unwrap_err()
            .contains("skipped scenario")
    );
}

#[test]
fn skipped_rejects_uncaught_negative_control_outcomes() {
    assert!(
        require_caught_control_outcomes(
            [super::super::super::control::WireMutationOutcome::Survived],
            "skipped scenario",
        )
        .unwrap_err()
        .contains("uncaught negative control")
    );
}

#[test]
fn non_disputed_automated_scenario_requires_an_adapter() {
    assert!(
        validate_declared_adapter_inventory(&[], WireAutomationMode::Automated, WireScenarioOutcome::Passed,).is_err()
    );
    assert!(
        validate_declared_adapter_inventory(&[], WireAutomationMode::Automated, WireScenarioOutcome::Disputed,).is_ok()
    );
}

#[test]
fn platform_binding_rejects_platform_adapter_without_target() {
    let target = WireTarget {
        automation: WireAutomationMode::Automated,
        environment: WireEnvironment::Headless,
        platform_target: None,
    };

    assert!(
        validate_platform_binding(&[WireAdapter::PlatformBuild], &[], &target,)
            .unwrap_err()
            .contains("requires an exact")
    );
}

#[test]
fn platform_binding_accepts_exact_android_build_contract() {
    let target = WireTarget {
        automation: WireAutomationMode::Automated,
        environment: WireEnvironment::Platform,
        platform_target: Some(WirePlatformTarget::AndroidArm64),
    };

    assert!(
        validate_platform_binding(
            &[WireAdapter::PlatformBuild],
            &[
                WireCapability::AndroidToolchain,
                WireCapability::CompleteDescendantContainment,
            ],
            &target,
        )
        .is_ok()
    );
}

#[test]
fn target_device_facts_must_equal_the_subject_target() {
    let target = WireTarget {
        automation: WireAutomationMode::Automated,
        environment: WireEnvironment::Platform,
        platform_target: Some(WirePlatformTarget::Ios),
    };
    let decisions = vec![target_device_decision(WirePlatformTarget::Windows)];

    assert!(
        validate_capabilities(&decisions, &target)
            .unwrap_err()
            .contains("differ from the scenario subject target")
    );
}

#[test]
fn stale_authority_digest_is_rejected() {
    let (metadata, controls, mut authority) = authority_parts();
    assert!(authority::validate_parts(&metadata, &controls, &authority).is_ok());

    authority.policy_digest = EvidenceDigest::from_bytes(b"changed policy");

    assert!(
        authority::validate_parts(&metadata, &controls, &authority)
            .unwrap_err()
            .contains("authority digest")
    );
}

#[test]
fn wire_authority_digest_matches_the_domain_authority_formula() {
    let metadata = crate::evidence::outcome_tests::metadata();
    let policy = crate::evidence::outcome_tests::policy();
    let domain_authority =
        crate::evidence::outcome_tests::authority(&metadata, &policy, crate::ScenarioReviewStatus::Approved);
    let wire_metadata = WireScenarioMetadata {
        execution: WireExecutionIdentity::from_execution_id(domain_authority.execution_id()),
        case_row_ordinal: None,
        reviewed_source_path: domain_authority.reviewed_source_path().to_str().unwrap().to_owned(),
        source_line: u64::try_from(metadata.source_line).unwrap(),
        feature: metadata.feature.clone(),
        scenario: metadata.scenario.clone(),
        requirement_id: metadata.requirement_id.clone(),
        criticality: metadata.criticality,
        oracle_class: metadata.oracle_class,
        oracle_independence: metadata.oracle_independence,
        automation: metadata.automation.into(),
        environment: metadata.environment.into(),
        platform_target: metadata.platform_target.map(Into::into),
    };
    let wire_controls = WireDeclaredControls {
        clock: metadata.clock.into(),
        randomness: metadata.randomness.into(),
        adapters: metadata.adapters.iter().copied().map(Into::into).collect(),
        capabilities: metadata.capabilities.iter().copied().map(Into::into).collect(),
    };
    let wire_authority = WireScenarioAuthority {
        evidence_id: policy.evidence_id().clone(),
        oracle_id: policy.oracle_id().clone(),
        oracle_observation_ids: policy
            .oracle_observation_ids()
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        negative_control_ids: policy
            .negative_control_bindings()
            .iter()
            .map(|binding| binding.negative_control().id.clone())
            .collect(),
        catalog_digest: EvidenceDigest::from_bytes(b"catalog"),
        policy_digest: policy.digest(),
        review_status: domain_authority.review_status().into(),
        reviewed_source_digest: domain_authority.reviewed_source_digest().clone(),
        feature_corpus_digest: domain_authority.feature_corpus_digest().clone(),
        fixture_inventory_digest: EvidenceDigest::from_bytes(b"fixtures"),
        authority_digest: domain_authority.digest().clone(),
    };

    assert_eq!(
        authority::expected_digest(&wire_metadata, &wire_controls, &wire_authority,),
        domain_authority.digest().clone(),
    );
}

#[test]
fn scenario_artifact_logical_paths_are_unique() {
    let artifact = |id: &str, bytes: &[u8]| WireArtifact {
        artifact_id: id.to_owned(),
        logical_path: "artifacts/shared.bin".to_owned(),
        media_type: "application/octet-stream".to_owned(),
        content: WireBytes::from_bytes(bytes),
    };
    let artifacts = vec![
        artifact("artifact.first", b"first"),
        artifact("artifact.second", b"second"),
    ];

    assert!(validate_artifacts(&artifacts).unwrap_err().contains("logical paths"));
}

#[test]
fn mismatch_and_failure_must_be_exactly_correlated() {
    let mismatch = observation("observation.mismatch", WireObservationVerdict::Mismatch);
    assert!(
        validate_observation_failures(std::slice::from_ref(&mismatch), &[],)
            .unwrap_err()
            .contains("lacks exactly one")
    );

    let failure = WireScenarioFailure::ObservationMismatch {
        observation: mismatch.clone(),
    };
    assert!(validate_observation_failures(std::slice::from_ref(&mismatch), &[failure],).is_ok());
}

#[test]
fn unavailable_capability_does_not_require_a_failure_entry() {
    let unavailable = decision(CapabilityPreflightStatus::Unavailable);

    assert!(validate_capability_failures(std::slice::from_ref(&unavailable), &[],).is_ok());
}

#[test]
fn capability_failure_must_reference_an_equal_decision() {
    let unavailable = decision(CapabilityPreflightStatus::Unavailable);
    let failed = decision(CapabilityPreflightStatus::Failed);
    let failure = WireScenarioFailure::Capability { decision: failed };

    assert!(
        validate_capability_failures(&[unavailable], &[failure])
            .unwrap_err()
            .contains("equal non-available decision")
    );
}

#[test]
fn teardown_failures_must_be_present_in_both_ledgers() {
    let teardown = WireTeardown::Completed {
        phases: vec![WireTeardownPhase {
            phase: "close-adapters".to_owned(),
            observations: Vec::new(),
            failures: vec![WireTeardownFailure {
                resource: "runtime-play".to_owned(),
                message: "close failed".to_owned(),
            }],
        }],
    };
    assert!(
        validate_teardown_failures(&teardown, &[])
            .unwrap_err()
            .contains("phase failure")
    );

    let failure = WireScenarioFailure::Teardown {
        phase: "close-adapters".to_owned(),
        resource: "runtime-play".to_owned(),
        message: "close failed".to_owned(),
    };
    assert!(validate_teardown_failures(&teardown, &[failure]).is_ok());
}

#[test]
fn fixture_failure_must_expect_the_scenario_fixture() {
    let fixture = WireFixture {
        name: "scenario".to_owned(),
        source_kind: WireFixtureSourceKind::Local,
        source_digest: EvidenceDigest::from_bytes(b"scenario fixture"),
        files: Vec::new(),
    };
    let failure = WireScenarioFailure::FixtureBinding {
        expected: WireFixture {
            name: "other".to_owned(),
            source_kind: WireFixtureSourceKind::Local,
            source_digest: EvidenceDigest::from_bytes(b"other fixture"),
            files: Vec::new(),
        },
        observed_source_kind: WireFixtureSourceKind::Local,
        observed_name: "observed".to_owned(),
        observed_digest: None,
    };

    assert!(
        validate_fixture_failures(Some(&fixture), &[failure])
            .unwrap_err()
            .contains("different scenario fixture")
    );
}

#[test]
fn unavailable_terminal_requires_unavailable_without_failed_decision() {
    let (metadata, controls, authority) = authority_parts();
    let mut execution = not_started(
        WireTeardownNotStartedReason::CapabilityUnavailable,
        decision(CapabilityPreflightStatus::Unavailable),
        Vec::new(),
    );
    execution.outcome = WireScenarioOutcome::Unavailable;
    let valid = WireScenarioBody {
        metadata: metadata.clone(),
        fixture: None,
        declared_controls: controls.clone(),
        authority: authority.clone(),
        execution,
    };
    super::validate_terminal(&valid).unwrap();

    let mut unavailable_execution = not_started(
        WireTeardownNotStartedReason::CapabilityUnavailable,
        decision(CapabilityPreflightStatus::Available),
        Vec::new(),
    );
    unavailable_execution.outcome = WireScenarioOutcome::Unavailable;
    let missing_unavailable = WireScenarioBody {
        metadata,
        fixture: None,
        declared_controls: controls,
        authority,
        execution: unavailable_execution,
    };
    assert!(
        super::validate_terminal(&missing_unavailable)
            .unwrap_err()
            .contains("unavailable scenario lacks unavailable capability evidence")
    );

    let mut with_failed = valid;
    with_failed
        .execution
        .capability_decisions
        .push(decision(CapabilityPreflightStatus::Failed));
    assert!(
        super::validate_terminal(&with_failed)
            .unwrap_err()
            .contains("unavailable scenario lacks unavailable capability evidence")
    );
}
