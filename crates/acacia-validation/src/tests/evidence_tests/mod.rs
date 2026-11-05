use crate::{
    AssessmentError, EvidenceArtifact, EvidenceBundle, EvidenceDefinitionId, EvidenceDigest,
    EvidenceIssue, EvidenceMapping, EvidenceSubject, MutationEvidence, MutationId, MutationOutcome,
    MutationSource, NegativeControlId, ObservationKind, OracleId, RequirementId, RunIdentity,
    TargetCardinality, ValidationOutcome,
};

#[test]
fn valid_evidence_is_content_addressed_and_run_bound() {
    let run = run("valid");
    let mapping = mapping(&run, "independent-model");
    let mutation = mutation(
        &run,
        &mapping,
        "known-bad",
        "known-bad",
        MutationOutcome::Caught,
    );
    let mapping = mapping
        .with_negative_control(
            &run,
            control_id("known-bad"),
            mutation,
            artifact("negative", b"known bad was rejected"),
            targets(),
        )
        .unwrap();
    let bundle = EvidenceBundle::new(run.clone(), vec![mapping.clone()]).unwrap();

    assert_eq!(bundle.run().id(), mapping.run_id());
    assert_eq!(mapping.artifact().byte_len(), b"primary passed".len());
    assert_eq!(mapping.targets().expected_count(), 2);
    assert_eq!(mapping.targets().observed_count(), 2);
    assert_eq!(
        mapping.targets().observed_targets(),
        &["case-a".to_owned(), "case-b".to_owned()]
    );
    assert!(mapping.evidence_id().as_str().starts_with("sha256:"));
    assert!(mapping.observation_digest().as_str().starts_with("sha256:"));
    assert!(
        mapping
            .negative_controls()
            .first()
            .unwrap()
            .observation_digest()
            .as_str()
            .starts_with("sha256:")
    );
    bundle.validate().unwrap();
}

#[test]
fn run_identity_rejects_missing_and_forged_fields() {
    let valid = run("run-validation");

    let missing_fields = RunIdentity::new(
        "",
        EvidenceDigest::from_bytes(b"repository snapshot"),
        "",
        "",
        crate::provenance::test_run_provenance(),
    )
    .unwrap_err();
    for field in ["invocation_id", "executor", "environment"] {
        assert!(has_issue(&missing_fields, |issue| matches!(
            issue,
            EvidenceIssue::MissingRunField { field: actual } if *actual == field
        )));
    }

    let mut missing = valid.clone();
    missing.subject_digest = EvidenceDigest(String::new());
    let error = EvidenceBundle {
        run: missing,
        mappings: Vec::new(),
    }
    .validate()
    .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::InvalidDigest {
            component: "subject",
            ..
        }
    )));

    let mut forged = valid;
    forged.id = EvidenceDigest::from_bytes(b"a forged run identity");
    let error = EvidenceBundle {
        run: forged,
        mappings: Vec::new(),
    }
    .validate()
    .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::RunIdentityDigestMismatch
    )));
}

#[test]
fn mapping_from_another_run_is_rejected() {
    let expected_run = run("expected-run");
    let other_run = run("other-run");
    let foreign_mapping = mapping(&other_run, "independent-model");

    let error = EvidenceBundle {
        run: expected_run,
        mappings: vec![foreign_mapping],
    }
    .validate()
    .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::MappingRunMismatch { mapping_index: 0 }
    )));

    let mut missing_run = mapping(&other_run, "independent-model");
    missing_run.run_id = EvidenceDigest(String::new());
    let error = invalid_mapping_bundle(&other_run, missing_run);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::InvalidDigest {
            component: "mapping-run",
            mapping_index: Some(0),
            ..
        }
    )));
}

#[test]
fn a_plausible_environment_label_cannot_substitute_for_the_run_environment() {
    let run = run("environment-binding");
    let substituted = EvidenceSubject::new(
        EvidenceDefinitionId::parse("evidence.test-evidence-digest-binding").unwrap(),
        requirement_id(),
        oracle_id("independent-model"),
        "unit-tests",
    )
    .unwrap();

    let error = EvidenceMapping::new(
        &run,
        substituted,
        ValidationOutcome::Passed,
        artifact("substituted-environment", b"passed elsewhere"),
        targets(),
    )
    .unwrap_err();

    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::MappingEnvironmentMismatch { mapping_index: 0 }
    )));
}

#[test]
fn artifact_bytes_length_and_digest_are_revalidated() {
    let run = run("artifact-integrity");

    let mut changed_bytes = mapping(&run, "independent-model");
    changed_bytes.observation.artifact.content[0] ^= 1;
    let error = invalid_mapping_bundle(&run, changed_bytes);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::ArtifactDigestMismatch {
            mapping_index: 0,
            observation: ObservationKind::Primary,
        }
    )));

    let mut missing_digest = mapping(&run, "independent-model");
    missing_digest.observation.artifact.digest = EvidenceDigest(String::new());
    let error = invalid_mapping_bundle(&run, missing_digest);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::InvalidDigest {
            component: "artifact",
            mapping_index: Some(0),
            observation: Some(ObservationKind::Primary),
        }
    )));

    let mut forged_length = mapping(&run, "independent-model");
    forged_length.observation.artifact.byte_len += 1;
    let error = invalid_mapping_bundle(&run, forged_length);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::ArtifactLengthMismatch {
            mapping_index: 0,
            observation: ObservationKind::Primary,
            ..
        }
    )));
}

#[test]
fn forged_or_missing_observation_and_evidence_digests_are_rejected() {
    let run = run("digest-integrity");

    let mut forged_observation = mapping(&run, "independent-model");
    forged_observation.observation.digest = EvidenceDigest::from_bytes(b"forged observation");
    let error = invalid_mapping_bundle(&run, forged_observation);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::ObservationDigestMismatch {
            mapping_index: 0,
            observation: ObservationKind::Primary,
        }
    )));

    let mut missing_evidence_id = mapping(&run, "independent-model");
    missing_evidence_id.evidence_id = EvidenceDigest(String::new());
    let error = invalid_mapping_bundle(&run, missing_evidence_id);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::InvalidDigest {
            component: "evidence",
            mapping_index: Some(0),
            ..
        }
    )));
}

#[test]
fn target_cardinality_cannot_be_zero_duplicate_incomplete_or_forged() {
    let zero = TargetCardinality::new("scenario", 0, Vec::new()).unwrap_err();
    assert!(has_issue(&zero, |issue| matches!(
        issue,
        EvidenceIssue::ZeroExpectedTargetCount { .. }
    )));

    let duplicate =
        TargetCardinality::new("scenario", 2, vec!["same".to_owned(), "same".to_owned()])
            .unwrap_err();
    assert!(has_issue(&duplicate, |issue| matches!(
        issue,
        EvidenceIssue::DuplicateObservedTarget { target, .. } if target == "same"
    )));

    let run = run("target-cardinality");
    let incomplete = EvidenceMapping::new(
        &run,
        subject("independent-model"),
        ValidationOutcome::Passed,
        artifact("incomplete", b"one of two"),
        TargetCardinality::new("scenario", 2, vec!["case-a".to_owned()]).unwrap(),
    )
    .unwrap_err();
    assert!(has_issue(&incomplete, |issue| matches!(
        issue,
        EvidenceIssue::IncompletePassingTargets {
            expected: 2,
            observed: 1,
            ..
        }
    )));

    let mut forged_count = mapping(&run, "independent-model");
    forged_count.observation.targets.observed_count = 1;
    let error = invalid_mapping_bundle(&run, forged_count);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::ObservedTargetCountMismatch {
            declared: 1,
            actual: 2,
            ..
        }
    )));
}

#[test]
fn negative_control_must_bind_to_same_evidence_run_requirement_and_oracle() {
    let run = run("control-binding");
    let base = controlled_mapping(&run, "independent-model");

    let mut wrong_evidence = base.clone();
    wrong_evidence.negative_controls[0].evidence_id =
        EvidenceDigest::from_bytes(b"another mapping");
    assert_control_binding_issue(&run, wrong_evidence, "evidence_id");

    let mut wrong_run = base.clone();
    wrong_run.negative_controls[0].run_id = EvidenceDigest::from_bytes(b"another run");
    assert_control_binding_issue(&run, wrong_run, "run_id");

    let mut wrong_requirement = base.clone();
    wrong_requirement.negative_controls[0].requirement_id =
        RequirementId::parse("test.evidence.other-requirement").unwrap();
    assert_control_binding_issue(&run, wrong_requirement, "requirement_id");

    let mut wrong_oracle = base;
    wrong_oracle.negative_controls[0].oracle_id = oracle_id("coupled-oracle");
    assert_control_binding_issue(&run, wrong_oracle, "oracle_id");
}

#[test]
fn negative_control_identity_is_bound_into_its_observation_digest() {
    let run = run("control-identity");
    let mut forged = controlled_mapping(&run, "independent-model");
    forged.negative_controls[0].id = control_id("different-control");

    let error = invalid_mapping_bundle(&run, forged);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::ObservationBindingMismatch {
            mapping_index: 0,
            observation: ObservationKind::NegativeControl,
            field: "verdict",
        }
    )));
}

#[test]
fn control_stolen_from_a_coupled_mapping_cannot_qualify_an_independent_mapping() {
    let run = run("stolen-control");
    let coupled = controlled_mapping(&run, "coupled-oracle");
    let mut independent = mapping(&run, "independent-model");
    independent.negative_controls = coupled.negative_controls;

    let error = invalid_mapping_bundle(&run, independent);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::NegativeControlBindingMismatch {
            mapping_index: 0,
            field: "evidence_id" | "oracle_id",
        }
    )));
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::ObservationBindingMismatch {
            mapping_index: 0,
            observation: ObservationKind::NegativeControl,
            field: "oracle_id",
        }
    )));
}

#[test]
fn control_must_cover_the_same_target_set_as_its_primary_observation() {
    let run = run("control-targets");
    let mapping = mapping(&run, "independent-model");
    let mutation = mutation(
        &run,
        &mapping,
        "known-bad",
        "known-bad",
        MutationOutcome::Caught,
    );
    let error = mapping
        .with_negative_control(
            &run,
            control_id("known-bad"),
            mutation,
            artifact("negative", b"detected only one case"),
            TargetCardinality::new("scenario", 1, vec!["case-a".to_owned()]).unwrap(),
        )
        .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::NegativeControlTargetMismatch { mapping_index: 0 }
    )));
}

#[test]
fn mutation_evidence_from_a_plausible_neighboring_source_cannot_be_substituted() {
    let run = run("mutation-source-binding");
    let mapping = mapping(&run, "independent-model");
    let substituted = MutationEvidence::new(
        mutation_id("known-bad"),
        MutationSource::code_under_test(EvidenceDigest::from_bytes(
            b"neighboring repository snapshot",
        )),
        mapping.observation_digest().clone(),
        MutationOutcome::Caught,
    )
    .unwrap();

    let error = mapping
        .with_negative_control(
            &run,
            control_id("known-bad"),
            substituted,
            artifact("negative", b"known bad was rejected elsewhere"),
            targets(),
        )
        .unwrap_err();

    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::MutationSourceMismatch { mapping_index: 0 }
    )));
}

#[test]
fn duplicate_evidence_records_are_rejected() {
    let run = run("duplicate-evidence");
    let mapping = mapping(&run, "independent-model");
    let error = EvidenceBundle {
        run,
        mappings: vec![mapping.clone(), mapping],
    }
    .validate()
    .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::DuplicateEvidenceId {
            mapping_index: 1,
            ..
        }
    )));
}

#[test]
fn assessment_refuses_a_forged_bundle_before_interpreting_outcomes() {
    let catalog = super::tests::complete_catalog_for_evidence_tests();
    let run = run("assessment-forgery");
    let mut forged = mapping(&run, "independent-model");
    forged.observation.artifact.content.push(b'!');
    let bundle = EvidenceBundle {
        run,
        mappings: vec![forged],
    };

    assert!(matches!(
        catalog.assess(&bundle),
        Err(AssessmentError::Evidence(_))
    ));
}

#[test]
fn assessment_rejects_evidence_bound_to_a_different_catalog() {
    let catalog = super::tests::complete_catalog_for_evidence_tests();
    let run = run("wrong-catalog");
    let bundle =
        EvidenceBundle::new(run.clone(), vec![mapping(&run, "independent-model")]).unwrap();

    assert!(matches!(
        catalog.assess(&bundle),
        Err(AssessmentError::CatalogDigestMismatch { expected, actual })
            if expected == catalog.digest().unwrap()
                && actual == *run.provenance().catalog_digest()
    ));
}

fn run(invocation: &str) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"repository snapshot"),
        "acacia-validation-tests",
        "unit-test",
        crate::provenance::test_run_provenance(),
    )
    .unwrap()
}

fn mapping(run: &RunIdentity, oracle: &str) -> EvidenceMapping {
    EvidenceMapping::new(
        run,
        subject(oracle),
        ValidationOutcome::Passed,
        artifact("primary", b"primary passed"),
        targets(),
    )
    .unwrap()
}

fn subject(oracle: &str) -> EvidenceSubject {
    EvidenceSubject::new(
        EvidenceDefinitionId::parse("evidence.test-evidence-digest-binding").unwrap(),
        requirement_id(),
        oracle_id(oracle),
        "unit-test",
    )
    .unwrap()
}

fn controlled_mapping(run: &RunIdentity, oracle: &str) -> EvidenceMapping {
    let mapping = mapping(run, oracle);
    let mutation = mutation(
        run,
        &mapping,
        "known-bad",
        "known-bad",
        MutationOutcome::Caught,
    );
    mapping
        .with_negative_control(
            run,
            control_id("known-bad"),
            mutation,
            artifact("negative", b"known bad was rejected"),
            targets(),
        )
        .unwrap()
}

fn mutation(
    _run: &RunIdentity,
    mapping: &EvidenceMapping,
    control: &str,
    mutation: &str,
    outcome: MutationOutcome,
) -> MutationEvidence {
    MutationEvidence::new(
        mutation_id(mutation),
        MutationSource::control_stimulus(
            control_id(control),
            format!("canonical stimulus for {control}"),
        ),
        mapping.observation_digest().clone(),
        outcome,
    )
    .unwrap()
}

fn artifact(locator: &str, content: &[u8]) -> EvidenceArtifact {
    EvidenceArtifact::new(
        format!("memory://{locator}"),
        "application/vnd.acacia.test-evidence",
        content.to_vec(),
    )
    .unwrap()
}

fn targets() -> TargetCardinality {
    TargetCardinality::new(
        "scenario",
        2,
        vec!["case-a".to_owned(), "case-b".to_owned()],
    )
    .unwrap()
}

fn requirement_id() -> RequirementId {
    RequirementId::parse("test.evidence.digest-binding").unwrap()
}

fn oracle_id(value: &str) -> OracleId {
    OracleId::parse(value).unwrap()
}

fn control_id(value: &str) -> NegativeControlId {
    NegativeControlId::parse(value).unwrap()
}

fn mutation_id(value: &str) -> MutationId {
    MutationId::parse(value).unwrap()
}

fn invalid_mapping_bundle(
    run: &RunIdentity,
    mapping: EvidenceMapping,
) -> crate::EvidenceValidationError {
    EvidenceBundle {
        run: run.clone(),
        mappings: vec![mapping],
    }
    .validate()
    .unwrap_err()
}

fn assert_control_binding_issue(run: &RunIdentity, mapping: EvidenceMapping, field: &'static str) {
    let error = invalid_mapping_bundle(run, mapping);
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::NegativeControlBindingMismatch {
            mapping_index: 0,
            field: actual,
        } if *actual == field
    )));
}

fn has_issue(
    error: &crate::EvidenceValidationError,
    predicate: impl Fn(&EvidenceIssue) -> bool,
) -> bool {
    error.issues().iter().any(predicate)
}
