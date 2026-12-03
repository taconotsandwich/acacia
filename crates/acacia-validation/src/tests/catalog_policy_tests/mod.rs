use crate::{
    CatalogCompleteness, CatalogIssue, CatalogParseError, EvidenceArtifact, EvidenceBundle, EvidenceDefinitionId,
    EvidenceDigest, EvidenceIssue, EvidenceMapping, EvidenceSubject, MutationId, NegativeControl, NegativeControlId,
    Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength, RequiredEvidence, Requirement,
    RequirementCriticality, RequirementId, RequirementInventory, RunIdentity, SourceAuthority, SourceDisposition,
    SourceProvenance, SourceUse, TargetCardinality, ValidationCatalog, ValidationOutcome, VerificationBoundary,
};

#[test]
fn catalog_json_round_trips_only_in_canonical_order() {
    let catalog = catalog(vec![
        requirement("test.catalog.second"),
        requirement("test.catalog.first"),
    ]);
    let encoded = catalog.encode_json().unwrap();
    let parsed = ValidationCatalog::parse_json(&encoded).unwrap();

    assert_eq!(
        parsed
            .requirements
            .iter()
            .map(|requirement| requirement.id.as_str())
            .collect::<Vec<_>>(),
        ["test.catalog.first", "test.catalog.second"]
    );
    let noncanonical = encoded.replacen(',', ", ", 1);
    assert!(matches!(
        ValidationCatalog::parse_json(&noncanonical),
        Err(CatalogParseError::Noncanonical)
    ));
}

#[test]
fn stale_singular_control_field_is_rejected_instead_of_ignored() {
    let catalog = catalog(vec![requirement("test.catalog.no-control-alias")]);
    let mut encoded = serde_json::to_value(catalog).unwrap();
    encoded["requirements"][0]
        .as_object_mut()
        .unwrap()
        .insert("negative_control".to_owned(), serde_json::Value::Null);
    let encoded = serde_json::to_string(&encoded).unwrap();

    assert!(matches!(
        ValidationCatalog::parse_json(&encoded),
        Err(CatalogParseError::Json(_))
    ));
}

#[test]
fn normative_sources_must_be_explicitly_accepted() {
    for disposition in [
        SourceDisposition::RejectedStale,
        SourceDisposition::Contradictory,
        SourceDisposition::Disputed,
    ] {
        let mut requirement = requirement("test.source.explicit-disposition");
        requirement.sources[0].disposition = disposition;
        let error = catalog(vec![requirement]).validate().unwrap_err();
        assert!(error.issues().iter().any(|issue| matches!(
            issue,
            CatalogIssue::NonacceptedNormativeRequirementSource {
                disposition: actual,
                ..
            } if *actual == disposition
        )));
    }
}

#[test]
fn weak_or_self_referential_oracles_cannot_claim_independent_strength() {
    for class in [
        OracleClass::Property,
        OracleClass::RoundTrip,
        OracleClass::StructuralInspection,
        OracleClass::RegressionSnapshot,
    ] {
        let mut requirement = requirement("test.oracle.strength-contract");
        requirement.oracles[0].class = class;
        requirement.oracles[0].strength = OracleStrength::Proof;
        let error = catalog(vec![requirement]).validate().unwrap_err();
        assert!(error.issues().iter().any(|issue| matches!(
            issue,
            CatalogIssue::OracleStrengthContradictsClass {
                class: actual,
                strength: OracleStrength::Proof,
                ..
            } if *actual == class
        )));
    }
}

#[test]
fn implementation_internal_observation_cannot_claim_independence() {
    let mut requirement = requirement("test.oracle.boundary-contract");
    requirement.oracles[0].boundary = VerificationBoundary::ImplementationInternal;
    let error = catalog(vec![requirement]).validate().unwrap_err();
    assert!(
        error
            .issues()
            .iter()
            .any(|issue| matches!(issue, CatalogIssue::OracleIndependenceContradictsBoundary { .. }))
    );
}

#[test]
fn critical_claim_needs_strength_independence_and_a_real_boundary() {
    let mut requirement = requirement("test.oracle.critical-contract");
    requirement.criticality = RequirementCriticality::Critical;
    requirement.oracles[0].class = OracleClass::Property;
    requirement.oracles[0].strength = OracleStrength::Behavioral;
    requirement.negative_controls = vec![NegativeControl {
        id: control_id("wrong-result"),
        oracle_id: oracle_id("independent-model"),
        mutation_id: mutation_id("mutation.wrong-result"),
        mutation: "replace the expected result".to_owned(),
        expected_detection: "the oracle rejects the replacement".to_owned(),
    }];
    let error = catalog(vec![requirement]).validate().unwrap_err();
    assert!(
        error
            .issues()
            .iter()
            .any(|issue| matches!(issue, CatalogIssue::CriticalRequirementLacksQualifiedOracle { .. }))
    );
    assert!(
        error
            .issues()
            .iter()
            .any(|issue| matches!(issue, CatalogIssue::CriticalNegativeControlUsesUnqualifiedOracle { .. }))
    );
}

#[test]
fn evidence_definition_ids_are_globally_unique() {
    let first = requirement("test.evidence.first-owner");
    let mut second = requirement("test.evidence.second-owner");
    second.evidence[0].id = first.evidence[0].id.clone();
    let error = catalog(vec![first, second]).validate().unwrap_err();
    assert!(
        error
            .issues()
            .iter()
            .any(|issue| matches!(issue, CatalogIssue::DuplicateEvidenceDefinitionId { .. }))
    );
}

#[test]
fn negative_control_and_mutation_ids_are_globally_unique() {
    let mut first = requirement("test.controls.first-owner");
    first.negative_controls.push(negative_control(
        "wrong-result",
        "mutation.wrong-result",
        "independent-model",
    ));
    let mut second = requirement("test.controls.second-owner");
    second.negative_controls.push(negative_control(
        "wrong-result",
        "mutation.wrong-result",
        "independent-model",
    ));

    let error = catalog(vec![first, second]).validate().unwrap_err();
    assert!(
        error
            .issues()
            .iter()
            .any(|issue| matches!(issue, CatalogIssue::DuplicateNegativeControlId { .. }))
    );
    assert!(
        error
            .issues()
            .iter()
            .any(|issue| matches!(issue, CatalogIssue::DuplicateMutationId { .. }))
    );
}

#[test]
fn every_negative_control_names_an_oracle_with_primary_evidence() {
    let mut unknown = requirement("test.controls.unknown-oracle");
    unknown.negative_controls.push(negative_control(
        "unknown-oracle",
        "mutation.unknown-oracle",
        "missing-oracle",
    ));
    let error = catalog(vec![unknown]).validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::NegativeControlReferencesUnknownOracle { control_id, .. }
            if control_id.as_str() == "unknown-oracle"
    )));

    let mut no_evidence = requirement("test.controls.no-primary-evidence");
    no_evidence.oracles.push(Oracle {
        id: oracle_id("secondary-model"),
        class: OracleClass::StateTransition,
        independence: OracleIndependence::IndependentlyDerived,
        strength: OracleStrength::Independent,
        boundary: VerificationBoundary::IndependentReference,
        description: "A second independently encoded model.".to_owned(),
    });
    no_evidence.negative_controls.push(negative_control(
        "secondary-without-evidence",
        "mutation.secondary-without-evidence",
        "secondary-model",
    ));
    let error = catalog(vec![no_evidence]).validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::NegativeControlOracleLacksEvidence { control_id, .. }
            if control_id.as_str() == "secondary-without-evidence"
    )));
}

#[test]
fn canonical_catalog_order_includes_every_negative_control() {
    let mut requirement = requirement("test.controls.canonical-order");
    requirement.negative_controls = vec![
        negative_control("z-control", "mutation.z-control", "independent-model"),
        negative_control("a-control", "mutation.a-control", "independent-model"),
    ];
    let encoded = catalog(vec![requirement]).encode_json().unwrap();
    let parsed = ValidationCatalog::parse_json(&encoded).unwrap();
    assert_eq!(
        parsed.requirements[0]
            .negative_controls
            .iter()
            .map(|control| control.id.as_str())
            .collect::<Vec<_>>(),
        ["a-control", "z-control"]
    );
}

#[test]
fn one_run_cannot_impersonate_every_required_evidence_environment() {
    let mut requirement = requirement("test.evidence.all-environments");
    requirement.evidence.push(RequiredEvidence {
        id: evidence_id("test.evidence.all-environments.gpu"),
        oracle_id: oracle_id("independent-model"),
        environment: "gpu".to_owned(),
        required: true,
    });
    let catalog = catalog(vec![requirement.clone()]);
    catalog.validate().unwrap();
    let run = run(&catalog);

    let headless = mapping(
        &run,
        &requirement,
        &requirement.evidence[0],
        ValidationOutcome::Passed,
        "headless passed",
    );
    let missing_gpu = catalog
        .assess(&EvidenceBundle::new(run.clone(), vec![headless.clone()]).unwrap())
        .unwrap();
    assert_eq!(missing_gpu.requirements[0].outcome, ValidationOutcome::NotRun);

    let substituted_gpu = EvidenceMapping::new(
        &run,
        EvidenceSubject::new(
            requirement.evidence[1].id.clone(),
            requirement.id.clone(),
            requirement.evidence[1].oracle_id.clone(),
            requirement.evidence[1].environment.clone(),
        )
        .unwrap(),
        ValidationOutcome::Passed,
        artifact("gpu passed on a headless run"),
        targets(),
    );
    let error = substituted_gpu.unwrap_err();
    assert!(
        error
            .issues()
            .contains(&EvidenceIssue::MappingEnvironmentMismatch { mapping_index: 0 })
    );

    let gpu_run = run_in_environment(&catalog, "gpu");
    let unavailable_gpu = mapping(
        &gpu_run,
        &requirement,
        &requirement.evidence[1],
        ValidationOutcome::Unavailable,
        "gpu unavailable",
    );
    let unavailable = catalog
        .assess(&EvidenceBundle::new(gpu_run, vec![unavailable_gpu]).unwrap())
        .unwrap();
    assert_eq!(unavailable.requirements[0].outcome, ValidationOutcome::Unavailable);
}

#[test]
fn evidence_cannot_substitute_definition_or_environment_identity() {
    let requirement = requirement("test.evidence.no-substitution");
    let catalog = catalog(vec![requirement.clone()]);
    let run = run(&catalog);

    let wrong_definition = EvidenceMapping::new(
        &run,
        EvidenceSubject::new(
            evidence_id("test.evidence.unknown-definition"),
            requirement.id.clone(),
            oracle_id("independent-model"),
            "headless",
        )
        .unwrap(),
        ValidationOutcome::Passed,
        artifact("wrong definition"),
        targets(),
    )
    .unwrap();
    let assessment = catalog
        .assess(&EvidenceBundle::new(run.clone(), vec![wrong_definition]).unwrap())
        .unwrap();
    assert_eq!(assessment.requirements[0].outcome, ValidationOutcome::Disputed);

    let error = EvidenceMapping::new(
        &run,
        EvidenceSubject::new(
            requirement.evidence[0].id.clone(),
            requirement.id.clone(),
            oracle_id("independent-model"),
            "different-host",
        )
        .unwrap(),
        ValidationOutcome::Passed,
        artifact("wrong environment"),
        targets(),
    )
    .unwrap_err();
    assert!(
        error
            .issues()
            .contains(&EvidenceIssue::MappingEnvironmentMismatch { mapping_index: 0 })
    );
}

#[test]
fn partial_catalog_admits_candidate_only_context_but_never_qualifies_scope() {
    let mut requirement = requirement("test.catalog.partial-candidate-context");
    requirement.sources = vec![SourceProvenance {
        origin: "candidate notes".to_owned(),
        revision: "unreconciled".to_owned(),
        document: "candidate.md".to_owned(),
        locator: "context only".to_owned(),
        authority: SourceAuthority::UntrustedCandidate,
        source_use: SourceUse::Contextual,
        disposition: SourceDisposition::Disputed,
    }];
    let catalog = ValidationCatalog {
        completeness: CatalogCompleteness::Partial {
            rationale: "the fixture covers one candidate-only requirement".to_owned(),
            omitted_scopes: vec!["requirements with trusted normative sources".to_owned()],
        },
        ..catalog(vec![requirement.clone()])
    };
    catalog.validate().unwrap();
    let run = run(&catalog);

    let passed = mapping(
        &run,
        &requirement,
        &requirement.evidence[0],
        ValidationOutcome::Passed,
        "candidate context passed",
    );
    let assessment = catalog
        .assess(&EvidenceBundle::new(run, vec![passed]).unwrap())
        .unwrap();
    assert_eq!(assessment.requirements[0].outcome, ValidationOutcome::Passed);
    assert_eq!(assessment.outcome(), ValidationOutcome::NotRun);
    assert!(!assessment.qualifies_scope());
}

fn requirement(id: &str) -> Requirement {
    let requirement_id = RequirementId::parse(id).unwrap();
    Requirement {
        id: requirement_id,
        statement: "A formal policy fixture.".to_owned(),
        criticality: RequirementCriticality::Required,
        sources: vec![SourceProvenance {
            origin: "acacia".to_owned(),
            revision: "fixture-revision".to_owned(),
            document: "catalog_policy_tests.rs".to_owned(),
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
            description: "Compare against an independently encoded model.".to_owned(),
        }],
        evidence: vec![RequiredEvidence {
            id: evidence_id(&format!("{id}.headless")),
            oracle_id: oracle_id("independent-model"),
            environment: "headless".to_owned(),
            required: true,
        }],
        negative_controls: Vec::new(),
    }
}

fn catalog(requirements: Vec<Requirement>) -> ValidationCatalog {
    let expected_requirement_ids = requirements.iter().map(|requirement| requirement.id.clone()).collect();
    ValidationCatalog {
        scope: "formal catalog policy fixture".to_owned(),
        completeness: CatalogCompleteness::Complete {
            inventory: RequirementInventory {
                provenance: SourceProvenance {
                    origin: "acacia".to_owned(),
                    revision: "fixture-revision".to_owned(),
                    document: "catalog_policy_tests.rs".to_owned(),
                    locator: "catalog".to_owned(),
                    authority: SourceAuthority::RepositoryContract,
                    source_use: SourceUse::Normative,
                    disposition: SourceDisposition::Accepted,
                },
                expected_requirement_ids,
            },
        },
        requirements,
    }
}

fn mapping(
    run: &RunIdentity,
    requirement: &Requirement,
    definition: &RequiredEvidence,
    outcome: ValidationOutcome,
    label: &str,
) -> EvidenceMapping {
    EvidenceMapping::new(
        run,
        EvidenceSubject::new(
            definition.id.clone(),
            requirement.id.clone(),
            definition.oracle_id.clone(),
            definition.environment.clone(),
        )
        .unwrap(),
        outcome,
        artifact(label),
        targets(),
    )
    .unwrap()
}

fn run(catalog: &ValidationCatalog) -> RunIdentity {
    run_in_environment(catalog, "headless")
}

fn run_in_environment(catalog: &ValidationCatalog, environment: &str) -> RunIdentity {
    RunIdentity::new(
        "catalog-policy",
        EvidenceDigest::from_bytes(b"source"),
        "acacia-validation-tests",
        environment,
        crate::provenance::test_run_provenance_with_catalog(catalog.digest().unwrap()),
    )
    .unwrap()
}

fn artifact(label: &str) -> EvidenceArtifact {
    EvidenceArtifact::new(
        format!("memory://{label}"),
        "application/vnd.acacia.validation-test",
        label.as_bytes().to_vec(),
    )
    .unwrap()
}

fn targets() -> TargetCardinality {
    TargetCardinality::new("test-case", 1, vec!["case-001".to_owned()]).unwrap()
}

fn evidence_id(value: &str) -> EvidenceDefinitionId {
    EvidenceDefinitionId::parse(value).unwrap()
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

fn negative_control(id: &str, mutation: &str, oracle: &str) -> NegativeControl {
    NegativeControl {
        id: control_id(id),
        oracle_id: oracle_id(oracle),
        mutation_id: mutation_id(mutation),
        mutation: format!("apply {mutation}"),
        expected_detection: format!("{oracle} rejects {mutation}"),
    }
}

#[test]
fn bounded_model_check_requires_proof_strength_without_claiming_independence() {
    let mut requirement = requirement("test.oracle.bounded-proof");
    requirement.oracles[0].class = OracleClass::BoundedModelCheck;
    requirement.oracles[0].strength = OracleStrength::Proof;
    requirement.oracles[0].independence = OracleIndependence::ImplementationCoupled;
    requirement.oracles[0].boundary = VerificationBoundary::ImplementationInternal;
    assert!(catalog(vec![requirement.clone()]).validate().is_ok());
    requirement.oracles[0].strength = OracleStrength::Behavioral;
    let error = catalog(vec![requirement]).validate().unwrap_err();
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        CatalogIssue::OracleStrengthContradictsClass {
            class: OracleClass::BoundedModelCheck,
            ..
        }
    )));
}
