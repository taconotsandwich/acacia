use crate::{
    CatalogCompleteness, CatalogIssue, EvidenceArtifact, EvidenceBundle, EvidenceDefinitionId, EvidenceDigest,
    EvidenceMapping, EvidenceSubject, MutationEvidence, MutationId, MutationOutcome, MutationSource, NegativeControl,
    NegativeControlId, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength, RequiredEvidence,
    Requirement, RequirementCriticality, RequirementId, RequirementInventory, RunIdentity, SourceAuthority,
    SourceDisposition, SourceProvenance, SourceUse, TargetCardinality, ValidationCatalog, ValidationOutcome,
    VerificationBoundary,
};

#[test]
fn catalog_rejects_duplicate_requirement_ids() {
    let requirement = representative_requirement("test.catalog.unique-id");
    let completeness = complete_completeness(vec![requirement.id.clone()]);
    let catalog = ValidationCatalog {
        scope: "duplicate-id fixture".to_owned(),
        completeness,
        requirements: vec![requirement.clone(), requirement],
    };

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::DuplicateRequirementId { id }
            if id.as_str() == "test.catalog.unique-id"
    )));
}

#[test]
fn catalog_requires_explicit_source_provenance() {
    let mut missing_source = representative_requirement("test.catalog.missing-source");
    missing_source.sources.clear();
    let catalog = complete_catalog(missing_source);
    let error = catalog.validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::MissingSourceProvenance { id }
            if id.as_str() == "test.catalog.missing-source"
    )));

    let mut missing_revision = representative_requirement("test.catalog.missing-revision");
    missing_revision.sources[0].revision.clear();
    let catalog = complete_catalog(missing_revision);
    let error = catalog.validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::MissingSourceField {
            id,
            source_index: 0,
            field: "revision",
        } if id.as_str() == "test.catalog.missing-revision"
    )));
}

#[test]
fn critical_requirements_need_independent_oracles_and_negative_controls() {
    let mut requirement = representative_requirement("test.catalog.critical-policy");
    requirement.criticality = RequirementCriticality::Critical;
    requirement.oracles[0].independence = OracleIndependence::ImplementationCoupled;
    requirement.negative_controls.clear();
    let catalog = complete_catalog(requirement);

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::CriticalRequirementLacksIndependentOracle { id }
            if id.as_str() == "test.catalog.critical-policy"
    )));
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::CriticalRequirementLacksNegativeControl { id }
            if id.as_str() == "test.catalog.critical-policy"
    )));
}

#[test]
fn contradictory_and_unknown_evidence_mappings_are_disputed() {
    let requirement = representative_requirement("test.mapping.known-requirement");
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();
    let run = evidence_run("contradictory", &catalog);

    let contradictory = catalog
        .assess(
            &EvidenceBundle::new(
                run.clone(),
                vec![
                    mapping(
                        &run,
                        "test.mapping.known-requirement",
                        "independent-model",
                        ValidationOutcome::Passed,
                    ),
                    mapping(
                        &run,
                        "test.mapping.known-requirement",
                        "independent-model",
                        ValidationOutcome::Failed,
                    ),
                ],
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(contradictory.requirements[0].outcome, ValidationOutcome::Disputed);

    let unknown_requirement = catalog
        .assess(
            &EvidenceBundle::new(
                run.clone(),
                vec![mapping(
                    &run,
                    "test.mapping.unknown-requirement",
                    "independent-model",
                    ValidationOutcome::Passed,
                )],
            )
            .unwrap(),
        )
        .unwrap();
    let unknown_assessment = unknown_requirement
        .requirements
        .iter()
        .find(|assessment| assessment.requirement_id.as_str() == "test.mapping.unknown-requirement")
        .unwrap();
    assert_eq!(unknown_assessment.outcome, ValidationOutcome::Disputed);

    let unknown_oracle = catalog
        .assess(
            &EvidenceBundle::new(
                run.clone(),
                vec![mapping(
                    &run,
                    "test.mapping.known-requirement",
                    "undeclared-oracle",
                    ValidationOutcome::Passed,
                )],
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(unknown_oracle.requirements[0].outcome, ValidationOutcome::Disputed);
}

#[test]
fn critical_pass_requires_executed_independent_oracle_and_detected_control() {
    let mut requirement = representative_requirement("test.mapping.critical-qualification");
    requirement.criticality = RequirementCriticality::Critical;
    requirement.oracles.insert(
        0,
        Oracle {
            id: oracle_id("coupled-observation"),
            class: OracleClass::Scenario,
            independence: OracleIndependence::ImplementationCoupled,
            strength: OracleStrength::Behavioral,
            boundary: VerificationBoundary::ImplementationInternal,
            description: "Exercise the implementation's ordinary success path.".to_owned(),
        },
    );
    requirement.negative_controls = vec![NegativeControl {
        id: control_id("known-bad-input"),
        oracle_id: oracle_id("independent-model"),
        mutation_id: mutation_id("known-bad-input"),
        mutation: "Replace the expected value with a known-bad value.".to_owned(),
        expected_detection: "The independent model rejects the known-bad value.".to_owned(),
    }];
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();
    let run = evidence_run("critical-qualification", &catalog);

    let coupled_mapping = mapping(
        &run,
        "test.mapping.critical-qualification",
        "coupled-observation",
        ValidationOutcome::Passed,
    );
    let mutation = mutation_evidence(
        &coupled_mapping,
        "known-bad-input",
        "known-bad-input",
        MutationOutcome::Caught,
    );
    let coupled_mapping = coupled_mapping
        .with_negative_control(
            &run,
            control_id("known-bad-input"),
            mutation,
            artifact("coupled-control"),
            targets(),
        )
        .unwrap();
    let coupled_only = catalog
        .assess(&EvidenceBundle::new(run.clone(), vec![coupled_mapping]).unwrap())
        .unwrap();
    assert_eq!(coupled_only.requirements[0].outcome, ValidationOutcome::Disputed);

    let independent_without_control = mapping(
        &run,
        "test.mapping.critical-qualification",
        "independent-model",
        ValidationOutcome::Passed,
    );
    let coupled_with_control = mapping(
        &run,
        "test.mapping.critical-qualification",
        "coupled-observation",
        ValidationOutcome::Passed,
    );
    let mutation = mutation_evidence(
        &coupled_with_control,
        "known-bad-input",
        "known-bad-input",
        MutationOutcome::Caught,
    );
    let coupled_with_control = coupled_with_control
        .with_negative_control(
            &run,
            control_id("known-bad-input"),
            mutation,
            artifact("separate-coupled-control"),
            targets(),
        )
        .unwrap();
    let split_oracle_attack = catalog
        .assess(&EvidenceBundle::new(run.clone(), vec![independent_without_control, coupled_with_control]).unwrap())
        .unwrap();
    assert_eq!(split_oracle_attack.requirements[0].outcome, ValidationOutcome::Disputed);

    let assess_independent_control = |control_outcome| {
        let mapping = mapping(
            &run,
            "test.mapping.critical-qualification",
            "independent-model",
            ValidationOutcome::Passed,
        );
        let mutation = mutation_evidence(&mapping, "known-bad-input", "known-bad-input", control_outcome);
        let mapping = mapping
            .with_negative_control(
                &run,
                control_id("known-bad-input"),
                mutation,
                artifact(control_outcome.as_str()),
                targets(),
            )
            .unwrap();
        catalog
            .assess(&EvidenceBundle::new(run.clone(), vec![mapping]).unwrap())
            .unwrap()
            .requirements[0]
            .outcome
    };
    assert_eq!(
        assess_independent_control(MutationOutcome::Caught),
        ValidationOutcome::Passed
    );
    assert_eq!(
        assess_independent_control(MutationOutcome::Timeout),
        ValidationOutcome::NotRun
    );

    let missed_mapping = mapping(
        &run,
        "test.mapping.critical-qualification",
        "independent-model",
        ValidationOutcome::Passed,
    );
    let mutation = mutation_evidence(
        &missed_mapping,
        "known-bad-input",
        "known-bad-input",
        MutationOutcome::Survived,
    );
    let missed_mapping = missed_mapping
        .with_negative_control(
            &run,
            control_id("known-bad-input"),
            mutation,
            artifact("missed-control"),
            targets(),
        )
        .unwrap();
    let missed_control = catalog
        .assess(&EvidenceBundle::new(run, vec![missed_mapping]).unwrap())
        .unwrap();
    assert_eq!(missed_control.requirements[0].outcome, ValidationOutcome::Failed);
}

#[test]
fn outcome_vocabulary_is_explicit_and_stable() {
    assert_eq!(
        ValidationOutcome::ALL.map(ValidationOutcome::as_str),
        [
            "passed",
            "failed",
            "not-run",
            "skipped",
            "unavailable",
            "manual-required",
            "unsupported",
            "disputed",
        ]
    );
}

#[test]
fn partial_catalog_metadata_is_itself_validated() {
    let catalog = ValidationCatalog {
        scope: "partial fixture".to_owned(),
        completeness: CatalogCompleteness::Partial {
            rationale: String::new(),
            omitted_scopes: Vec::new(),
        },
        requirements: vec![representative_requirement("test.catalog.partial-metadata")],
    };

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().contains(&CatalogIssue::MissingPartialRationale));
    assert!(error.issues().contains(&CatalogIssue::MissingOmittedScope));
}

#[test]
fn complete_catalog_requires_an_exact_trusted_inventory_before_assessment() {
    let requirement = representative_requirement("test.catalog.inventory-member");
    let mut completeness = complete_completeness(vec![requirement_id("test.catalog.different-member")]);
    let CatalogCompleteness::Complete { inventory } = &mut completeness else {
        unreachable!("fixture constructs complete metadata");
    };
    inventory.provenance.authority = SourceAuthority::UntrustedCandidate;
    let catalog = ValidationCatalog {
        scope: "invalid complete fixture".to_owned(),
        completeness,
        requirements: vec![requirement],
    };

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().contains(&CatalogIssue::UntrustedCompleteInventory));
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::InventoryRequirementMissingFromCatalog { id }
            if id.as_str() == "test.catalog.different-member"
    )));
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::CatalogRequirementMissingFromInventory { id }
            if id.as_str() == "test.catalog.inventory-member"
    )));
    let empty_evidence = EvidenceBundle::new(unbound_evidence_run("invalid-catalog"), Vec::new()).unwrap();
    assert!(
        catalog.assess(&empty_evidence).is_err(),
        "invalid completeness metadata must not yield a qualifying assessment"
    );
}

#[test]
fn complete_catalog_rejects_candidate_only_normative_claims() {
    let mut requirement = representative_requirement("test.catalog.candidate-only");
    requirement.sources[0].authority = SourceAuthority::UntrustedCandidate;
    let catalog = complete_catalog(requirement);

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::UntrustedNormativeRequirementSource {
            id,
            source_index: 0,
        } if id.as_str() == "test.catalog.candidate-only"
    )));
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::CompleteRequirementLacksTrustedNormativeSource { id }
            if id.as_str() == "test.catalog.candidate-only"
    )));
}

#[test]
fn complete_catalog_allows_candidate_context_beside_a_trusted_normative_source() {
    let mut requirement = representative_requirement("test.catalog.trusted-with-context");
    requirement.sources.push(SourceProvenance {
        origin: "outdated candidate".to_owned(),
        revision: "unreconciled".to_owned(),
        document: "candidate.md".to_owned(),
        locator: "context only".to_owned(),
        authority: SourceAuthority::UntrustedCandidate,
        source_use: SourceUse::Contextual,
        disposition: SourceDisposition::Disputed,
    });
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();

    let run = evidence_run("trusted-with-context", &catalog);
    let evidence = EvidenceBundle::new(
        run.clone(),
        vec![mapping(
            &run,
            "test.catalog.trusted-with-context",
            "independent-model",
            ValidationOutcome::Passed,
        )],
    )
    .unwrap();
    assert!(catalog.assess(&evidence).unwrap().qualifies_scope());
}

#[test]
fn complete_catalog_requires_normative_not_merely_trusted_context() {
    let mut requirement = representative_requirement("test.catalog.trusted-context-only");
    requirement.sources[0].source_use = SourceUse::Contextual;
    let catalog = complete_catalog(requirement);

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::CompleteRequirementLacksTrustedNormativeSource { id }
            if id.as_str() == "test.catalog.trusted-context-only"
    )));
}

#[test]
fn complete_inventory_must_be_a_trusted_normative_source() {
    let requirement = representative_requirement("test.catalog.contextual-inventory");
    let mut catalog = complete_catalog(requirement);
    let CatalogCompleteness::Complete { inventory } = &mut catalog.completeness else {
        unreachable!("fixture constructs complete metadata");
    };
    inventory.provenance.source_use = SourceUse::Contextual;

    let error = catalog.validate().unwrap_err();
    assert!(error.issues().contains(&CatalogIssue::CompleteInventoryIsNotNormative));
}

fn complete_catalog(requirement: Requirement) -> ValidationCatalog {
    let completeness = complete_completeness(vec![requirement.id.clone()]);
    ValidationCatalog {
        scope: "test fixture".to_owned(),
        completeness,
        requirements: vec![requirement],
    }
}

pub(crate) fn complete_catalog_for_evidence_tests() -> ValidationCatalog {
    complete_catalog(representative_requirement("test.evidence.digest-binding"))
}

fn complete_completeness(expected_requirement_ids: Vec<RequirementId>) -> CatalogCompleteness {
    CatalogCompleteness::Complete {
        inventory: RequirementInventory {
            provenance: SourceProvenance {
                origin: "acacia-validation tests".to_owned(),
                revision: "test-fixture".to_owned(),
                document: "crates/acacia-validation/src/tests.rs".to_owned(),
                locator: "complete_completeness".to_owned(),
                authority: SourceAuthority::RepositoryContract,
                source_use: SourceUse::Normative,
                disposition: SourceDisposition::Accepted,
            },
            expected_requirement_ids,
        },
    }
}

fn representative_requirement(id: &str) -> Requirement {
    Requirement {
        id: requirement_id(id),
        statement: "A representative requirement used by catalog tests.".to_owned(),
        criticality: RequirementCriticality::Required,
        sources: vec![SourceProvenance {
            origin: "acacia".to_owned(),
            revision: "test-fixture".to_owned(),
            document: "crates/acacia-validation/src/tests.rs".to_owned(),
            locator: id.to_owned(),
            authority: SourceAuthority::RepositoryContract,
            source_use: SourceUse::Normative,
            disposition: SourceDisposition::Accepted,
        }],
        oracles: vec![Oracle {
            id: oracle_id("independent-model"),
            class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            strength: OracleStrength::Independent,
            boundary: VerificationBoundary::IndependentReference,
            description: "Compare with a separately encoded expected result.".to_owned(),
        }],
        evidence: vec![RequiredEvidence {
            id: EvidenceDefinitionId::parse(format!("evidence.{}", id.replace('.', "-"))).unwrap(),
            oracle_id: oracle_id("independent-model"),
            environment: "unit-test".to_owned(),
            required: true,
        }],
        negative_controls: Vec::new(),
    }
}

fn evidence_run(invocation: &str, catalog: &ValidationCatalog) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"test source tree"),
        "acacia-validation-tests",
        "unit-test",
        crate::provenance::test_run_provenance_with_catalog(catalog.digest().unwrap()),
    )
    .unwrap()
}

fn unbound_evidence_run(invocation: &str) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"test source tree"),
        "acacia-validation-tests",
        "unit-test",
        crate::provenance::test_run_provenance(),
    )
    .unwrap()
}

fn artifact(label: &str) -> EvidenceArtifact {
    EvidenceArtifact::new(
        format!("memory://{label}"),
        "application/vnd.acacia.test-evidence",
        label.as_bytes().to_vec(),
    )
    .unwrap()
}

fn targets() -> TargetCardinality {
    TargetCardinality::new("test-case", 1, vec!["fixture-001".to_owned()]).unwrap()
}

fn mapping(run: &RunIdentity, requirement: &str, oracle_id: &str, outcome: ValidationOutcome) -> EvidenceMapping {
    EvidenceMapping::new(
        run,
        EvidenceSubject::new(
            EvidenceDefinitionId::parse(format!("evidence.{}", requirement.replace('.', "-"))).unwrap(),
            requirement_id(requirement),
            self::oracle_id(oracle_id),
            "unit-test",
        )
        .unwrap(),
        outcome,
        artifact(&format!("{requirement}-{oracle_id}-{}", outcome.as_str())),
        targets(),
    )
    .unwrap()
}

fn mutation_evidence(
    mapping: &EvidenceMapping,
    control_id: &str,
    mutation_id: &str,
    outcome: MutationOutcome,
) -> MutationEvidence {
    MutationEvidence::new(
        self::mutation_id(mutation_id),
        MutationSource::control_stimulus(
            self::control_id(control_id),
            format!("canonical stimulus for {control_id}"),
        ),
        mapping.observation_digest().clone(),
        outcome,
    )
    .unwrap()
}

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).unwrap()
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

#[test]
fn assessment_error_source_named_digest_and_target_runtime_validation() {
    use crate::target_runtime::{
        CONTROLLED_FRAME_COUNT, PROTOCOL_VERSION, REQUEST_SCHEMA, RESULT_SCHEMA, TargetRuntimeFileIdentity,
        TargetRuntimeInputArtifact, TargetRuntimeRequest, TargetRuntimeResult, TargetRuntimeWorldProjection,
    };
    use crate::{AssessmentError, NamedDigest};
    use std::error::Error;

    let bad_catalog = ValidationCatalog {
        scope: "".to_owned(),
        completeness: complete_completeness(Vec::new()),
        requirements: Vec::new(),
    }
    .validate()
    .unwrap_err();
    let from_catalog = AssessmentError::from(bad_catalog);
    assert!(from_catalog.source().is_some());

    let bad_evidence = EvidenceDigest::parse("bad").unwrap_err();
    let from_evidence = AssessmentError::from(bad_evidence);
    assert!(from_evidence.source().is_some());

    let mismatch = AssessmentError::CatalogDigestMismatch {
        expected: EvidenceDigest::from_bytes(b"a"),
        actual: EvidenceDigest::from_bytes(b"b"),
    };
    assert!(mismatch.source().is_none());

    let named = NamedDigest::new("artifact-a", EvidenceDigest::from_bytes(b"payload")).unwrap();
    assert_eq!(named.name(), "artifact-a");

    let mut request = TargetRuntimeRequest {
        schema: REQUEST_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: "linux-x86_64".to_owned(),
        probe_id: "probe-1".to_owned(),
        device_id: "local".to_owned(),
        timestep_seconds_bits: (1.0f32 / 60.0).to_bits(),
        controlled_frame_count: CONTROLLED_FRAME_COUNT,
        package: TargetRuntimeInputArtifact {
            path: "/abs/pkg.tar".to_owned(),
            identity: TargetRuntimeFileIdentity {
                file_name: "pkg.tar".to_owned(),
                byte_length: 128,
                digest: EvidenceDigest::from_bytes(b"pkg"),
            },
        },
        executable: TargetRuntimeInputArtifact {
            path: "/abs/probe".to_owned(),
            identity: TargetRuntimeFileIdentity {
                file_name: "probe".to_owned(),
                byte_length: 64,
                digest: EvidenceDigest::from_bytes(b"probe"),
            },
        },
    };
    request.validate().unwrap();
    request.version = PROTOCOL_VERSION + 1;
    assert_eq!(
        request.validate().unwrap_err(),
        format!(
            "target-runtime request version {} is not {PROTOCOL_VERSION}",
            request.version
        )
    );
    request.version = PROTOCOL_VERSION;
    request.package.path = "relative/pkg.tar".to_owned();
    assert!(request.validate().is_err());

    let mut result = TargetRuntimeResult {
        schema: RESULT_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: request.target,
        probe_id: request.probe_id,
        device_id: request.device_id,
        timestep_seconds_bits: request.timestep_seconds_bits,
        launch_error: None,
        frame_count: CONTROLLED_FRAME_COUNT,
        world: TargetRuntimeWorldProjection {
            world_name: "probe".to_owned(),
            roots: Vec::new(),
        },
        launched_package: request.package.identity,
        launched_executable: request.executable.identity,
    };
    result.validate_protocol().unwrap();
    result.version = PROTOCOL_VERSION + 1;
    assert_eq!(
        result.validate_protocol().unwrap_err(),
        format!(
            "target-runtime result version {} is not {PROTOCOL_VERSION}",
            result.version
        )
    );
}
