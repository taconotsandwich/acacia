use crate::{
    representative_catalog, CatalogCompleteness, CatalogIssue, EvidenceMapping, NegativeControl,
    NegativeControlEvidence, NegativeControlOutcome, Oracle, OracleClass, OracleIndependence,
    Requirement, RequirementCriticality, RequirementId, RequirementIdError, RequirementInventory,
    SourceAuthority, SourceProvenance, ValidationCatalog, ValidationOutcome,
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

    let contradictory = catalog
        .assess(&[
            passed_mapping("test.mapping.known-requirement", "independent-model"),
            EvidenceMapping {
                requirement_id: requirement_id("test.mapping.known-requirement"),
                oracle_id: "independent-model".to_owned(),
                outcome: ValidationOutcome::Failed,
                negative_control: None,
            },
        ])
        .unwrap();
    assert_eq!(
        contradictory.requirements[0].outcome,
        ValidationOutcome::Disputed
    );

    let unknown_requirement = catalog
        .assess(&[passed_mapping(
            "test.mapping.unknown-requirement",
            "independent-model",
        )])
        .unwrap();
    let unknown_assessment = unknown_requirement
        .requirements
        .iter()
        .find(|assessment| assessment.requirement_id.as_str() == "test.mapping.unknown-requirement")
        .unwrap();
    assert_eq!(unknown_assessment.outcome, ValidationOutcome::Disputed);

    let unknown_oracle = catalog
        .assess(&[passed_mapping(
            "test.mapping.known-requirement",
            "undeclared-oracle",
        )])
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

    let coupled_only = catalog
        .assess(&[EvidenceMapping {
            requirement_id: requirement_id("test.mapping.critical-qualification"),
            oracle_id: "coupled-observation".to_owned(),
            outcome: ValidationOutcome::Passed,
            negative_control: Some(NegativeControlEvidence {
                id: "known-bad-input".to_owned(),
                outcome: NegativeControlOutcome::Detected,
            }),
        }])
        .unwrap();
    assert_eq!(
        coupled_only.requirements[0].outcome,
        ValidationOutcome::Disputed
    );

    let missed_control = catalog
        .assess(&[EvidenceMapping {
            requirement_id: requirement_id("test.mapping.critical-qualification"),
            oracle_id: "independent-model".to_owned(),
            outcome: ValidationOutcome::Passed,
            negative_control: Some(NegativeControlEvidence {
                id: "known-bad-input".to_owned(),
                outcome: NegativeControlOutcome::Missed,
            }),
        }])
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

    let evidence = catalog
        .requirements
        .iter()
        .map(|requirement| {
            let independent_oracle = requirement
                .oracles
                .iter()
                .find(|oracle| oracle.independence.is_independent())
                .unwrap();
            EvidenceMapping {
                requirement_id: requirement.id.clone(),
                oracle_id: independent_oracle.id.clone(),
                outcome: ValidationOutcome::Passed,
                negative_control: requirement.negative_control.as_ref().map(|control| {
                    NegativeControlEvidence {
                        id: control.id.clone(),
                        outcome: NegativeControlOutcome::Detected,
                    }
                }),
            }
        })
        .collect::<Vec<_>>();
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
    assert!(
        catalog.assess(&[]).is_err(),
        "invalid completeness metadata must not yield a qualifying assessment"
    );
}

fn complete_catalog(requirement: Requirement) -> ValidationCatalog {
    let completeness = complete_completeness(vec![requirement.id.clone()]);
    ValidationCatalog {
        scope: "test fixture".to_owned(),
        completeness,
        requirements: vec![requirement],
    }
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

fn passed_mapping(requirement: &str, oracle_id: &str) -> EvidenceMapping {
    EvidenceMapping {
        requirement_id: requirement_id(requirement),
        oracle_id: oracle_id.to_owned(),
        outcome: ValidationOutcome::Passed,
        negative_control: None,
    }
}

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).unwrap()
}
