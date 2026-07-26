use crate::{
    representative_catalog, CatalogCompleteness, CatalogIssue, EvidenceArtifact, EvidenceBundle,
    EvidenceDigest, EvidenceMapping, NegativeControl, NegativeControlOutcome, Oracle, OracleClass,
    OracleIndependence, Requirement, RequirementCriticality, RequirementId, RequirementIdError,
    RequirementInventory, RunIdentity, SourceAuthority, SourceProvenance, SourceUse,
    TargetCardinality, ValidationCatalog, ValidationOutcome,
};

#[test]
fn requirement_ids_use_a_stable_machine_format() {
    let id = RequirementId::parse("build.artifact.matches-target-format").unwrap();
    assert_eq!(id.as_str(), "build.artifact.matches-target-format");

    assert_eq!(
        RequirementId::parse("too-short").unwrap_err(),
        RequirementIdError::TooFewSegments
    );
    assert_eq!(
        RequirementId::parse("Build.artifact.format").unwrap_err(),
        RequirementIdError::InvalidCharacter('B')
    );
    assert_eq!(
        RequirementId::parse("build..format").unwrap_err(),
        RequirementIdError::EmptySegment
    );
}

#[test]
fn oracle_classes_use_a_stable_machine_format() {
    assert_eq!(
        OracleClass::ALL.map(OracleClass::as_str),
        [
            "property",
            "reference-model",
            "round-trip",
            "structural-inspection",
            "scenario",
            "state-transition",
            "metamorphic",
            "regression-snapshot",
            "external-conformance",
            "human-review",
        ]
    );
    for class in OracleClass::ALL {
        assert_eq!(class.as_str().parse::<OracleClass>().unwrap(), class);
    }
    assert_eq!(
        "self-confirming"
            .parse::<OracleClass>()
            .unwrap_err()
            .to_string(),
        "unknown oracle class `self-confirming`"
    );
}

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
    requirement.negative_control = None;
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
    let run = evidence_run("contradictory");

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
    assert_eq!(
        contradictory.requirements[0].outcome,
        ValidationOutcome::Disputed
    );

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
    assert_eq!(
        unknown_oracle.requirements[0].outcome,
        ValidationOutcome::Disputed
    );
}

#[test]
fn critical_pass_requires_executed_independent_oracle_and_detected_control() {
    let mut requirement = representative_requirement("test.mapping.critical-qualification");
    requirement.criticality = RequirementCriticality::Critical;
    requirement.oracles.insert(
        0,
        Oracle {
            id: "coupled-observation".to_owned(),
            class: OracleClass::Scenario,
            independence: OracleIndependence::ImplementationCoupled,
            description: "Exercise the implementation's ordinary success path.".to_owned(),
        },
    );
    requirement.negative_control = Some(NegativeControl {
        id: "known-bad-input".to_owned(),
        mutation: "Replace the expected value with a known-bad value.".to_owned(),
        expected_detection: "The independent model rejects the known-bad value.".to_owned(),
    });
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();
    let run = evidence_run("critical-qualification");

    let coupled_mapping = mapping(
        &run,
        "test.mapping.critical-qualification",
        "coupled-observation",
        ValidationOutcome::Passed,
    )
    .with_negative_control(
        "known-bad-input",
        NegativeControlOutcome::Detected,
        artifact("coupled-control"),
        targets(),
    )
    .unwrap();
    let coupled_only = catalog
        .assess(&EvidenceBundle::new(run.clone(), vec![coupled_mapping]).unwrap())
        .unwrap();
    assert_eq!(
        coupled_only.requirements[0].outcome,
        ValidationOutcome::Disputed
    );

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
    )
    .with_negative_control(
        "known-bad-input",
        NegativeControlOutcome::Detected,
        artifact("separate-coupled-control"),
        targets(),
    )
    .unwrap();
    let split_oracle_attack = catalog
        .assess(
            &EvidenceBundle::new(
                run.clone(),
                vec![independent_without_control, coupled_with_control],
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(
        split_oracle_attack.requirements[0].outcome,
        ValidationOutcome::Disputed
    );

    let assess_independent_control = |control_outcome| {
        let mapping = mapping(
            &run,
            "test.mapping.critical-qualification",
            "independent-model",
            ValidationOutcome::Passed,
        )
        .with_negative_control(
            "known-bad-input",
            control_outcome,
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
        assess_independent_control(NegativeControlOutcome::Detected),
        ValidationOutcome::Passed
    );
    assert_eq!(
        assess_independent_control(NegativeControlOutcome::NotRun),
        ValidationOutcome::Disputed
    );

    let missed_mapping = mapping(
        &run,
        "test.mapping.critical-qualification",
        "independent-model",
        ValidationOutcome::Passed,
    )
    .with_negative_control(
        "known-bad-input",
        NegativeControlOutcome::Missed,
        artifact("missed-control"),
        targets(),
    )
    .unwrap();
    let missed_control = catalog
        .assess(&EvidenceBundle::new(run, vec![missed_mapping]).unwrap())
        .unwrap();
    assert_eq!(
        missed_control.requirements[0].outcome,
        ValidationOutcome::Failed
    );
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
fn representative_seed_is_valid_but_cannot_claim_complete_scope() {
    let catalog = representative_catalog();
    catalog.validate().unwrap();
    assert!(!catalog.completeness.is_complete());
    assert!(catalog.requirements.iter().all(|requirement| {
        requirement
            .sources
            .iter()
            .all(|source| source.authority == SourceAuthority::UntrustedCandidate)
    }));

    let run = evidence_run("representative-seed");
    let evidence = catalog
        .requirements
        .iter()
        .map(|requirement| {
            let independent_oracle = requirement
                .oracles
                .iter()
                .find(|oracle| oracle.independence.is_independent())
                .unwrap();
            let mapping = EvidenceMapping::new(
                &run,
                requirement.id.clone(),
                independent_oracle.id.clone(),
                ValidationOutcome::Passed,
                artifact(requirement.id.as_str()),
                targets(),
            )
            .unwrap();
            if let Some(control) = &requirement.negative_control {
                mapping
                    .with_negative_control(
                        control.id.clone(),
                        NegativeControlOutcome::Detected,
                        artifact(&control.id),
                        targets(),
                    )
                    .unwrap()
            } else {
                mapping
            }
        })
        .collect::<Vec<_>>();
    let evidence = EvidenceBundle::new(run, evidence).unwrap();
    let assessment = catalog.assess(&evidence).unwrap();

    assert!(assessment
        .requirements
        .iter()
        .all(|requirement| requirement.outcome == ValidationOutcome::Passed));
    assert_eq!(assessment.outcome(), ValidationOutcome::NotRun);
    assert!(!assessment.qualifies_scope());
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
    assert!(error
        .issues()
        .contains(&CatalogIssue::MissingPartialRationale));
    assert!(error.issues().contains(&CatalogIssue::MissingOmittedScope));
}

#[test]
fn complete_catalog_requires_an_exact_trusted_inventory_before_assessment() {
    let requirement = representative_requirement("test.catalog.inventory-member");
    let mut completeness =
        complete_completeness(vec![requirement_id("test.catalog.different-member")]);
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
    assert!(error
        .issues()
        .contains(&CatalogIssue::UntrustedCompleteInventory));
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
    let empty_evidence = EvidenceBundle::new(evidence_run("invalid-catalog"), Vec::new()).unwrap();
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
    });
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();

    let run = evidence_run("trusted-with-context");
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
    assert!(error
        .issues()
        .contains(&CatalogIssue::CompleteInventoryIsNotNormative));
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
        }],
        oracles: vec![Oracle {
            id: "independent-model".to_owned(),
            class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            description: "Compare with a separately encoded expected result.".to_owned(),
        }],
        negative_control: None,
    }
}

fn evidence_run(invocation: &str) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"test source tree"),
        "acacia-validation-tests",
        "unit-test",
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

fn mapping(
    run: &RunIdentity,
    requirement: &str,
    oracle_id: &str,
    outcome: ValidationOutcome,
) -> EvidenceMapping {
    EvidenceMapping::new(
        run,
        requirement_id(requirement),
        oracle_id,
        outcome,
        artifact(&format!("{requirement}-{oracle_id}-{}", outcome.as_str())),
        targets(),
    )
    .unwrap()
}

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).unwrap()
}
