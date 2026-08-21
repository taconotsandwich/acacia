use crate::{
    CatalogCompleteness, EvidenceArtifact, EvidenceBundle, EvidenceBundleParseError,
    EvidenceDefinitionId, EvidenceDigest, EvidenceIssue, EvidenceMapping, EvidenceSubject,
    MutationEvidence, MutationId, MutationOutcome, MutationSource, NegativeControl,
    NegativeControlId, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
    RequiredEvidence, Requirement, RequirementCriticality, RequirementId, RequirementInventory,
    RunIdentity, SourceAuthority, SourceDisposition, SourceProvenance, SourceUse,
    TargetCardinality, ValidationCatalog, ValidationOutcome, VerificationBoundary,
};

#[test]
fn plural_controls_preserve_distinct_sources_in_canonical_order() {
    let run = unbound_run("plural-controls");
    let mapping = unbound_mapping(&run);
    let mapping = with_control(
        &run,
        mapping,
        "z-control",
        "mutation.z-control",
        MutationOutcome::Caught,
    );
    let mapping = with_control(
        &run,
        mapping,
        "a-control",
        "mutation.a-control",
        MutationOutcome::Caught,
    );

    assert_eq!(
        mapping
            .negative_controls()
            .iter()
            .map(|control| control.id().as_str())
            .collect::<Vec<_>>(),
        ["a-control", "z-control"]
    );
    assert_ne!(
        mapping.negative_controls()[0]
            .mutation_evidence()
            .source_digest(),
        mapping.negative_controls()[1]
            .mutation_evidence()
            .source_digest(),
        "sign and magnitude controls need distinct stimulus identities"
    );

    let bundle = EvidenceBundle::new(run.clone(), vec![mapping.clone()]).unwrap();
    assert_eq!(
        EvidenceBundle::parse_json(&bundle.encode_json()).unwrap(),
        bundle
    );

    let mut noncanonical = mapping;
    noncanonical.negative_controls.reverse();
    let error = EvidenceBundle {
        run: run.clone(),
        mappings: vec![noncanonical.clone()],
    }
    .validate()
    .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::NoncanonicalNegativeControlOrder { mapping_index: 0 }
    )));
    let encoded = EvidenceBundle {
        run,
        mappings: vec![noncanonical],
    }
    .encode_json();
    assert!(matches!(
        EvidenceBundle::parse_json(&encoded),
        Err(EvidenceBundleParseError::Noncanonical)
    ));
}

#[test]
fn duplicate_control_or_mutation_identity_is_rejected() {
    let run = unbound_run("duplicate-controls");
    let mapping = with_control(
        &run,
        unbound_mapping(&run),
        "first-control",
        "mutation.first",
        MutationOutcome::Caught,
    );

    let duplicate_control = control_mutation(
        &mapping,
        "first-control",
        "mutation.second",
        MutationOutcome::Caught,
    );
    let error = mapping
        .clone()
        .with_negative_control(
            &run,
            control_id("first-control"),
            duplicate_control,
            artifact("duplicate-control"),
            targets(),
        )
        .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::DuplicateNegativeControlId {
            mapping_index: 0,
            control_id,
        } if control_id.as_str() == "first-control"
    )));

    let duplicate_mutation = control_mutation(
        &mapping,
        "second-control",
        "mutation.first",
        MutationOutcome::Caught,
    );
    let error = mapping
        .with_negative_control(
            &run,
            control_id("second-control"),
            duplicate_mutation,
            artifact("duplicate-mutation"),
            targets(),
        )
        .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::DuplicateMutationId {
            mapping_index: 0,
            mutation_id,
        } if mutation_id.as_str() == "mutation.first"
    )));
}

#[test]
fn mutation_evidence_is_bound_to_its_primary_observation() {
    let run = unbound_run("mutation-observation-binding");
    let mapping = unbound_mapping(&run);
    let substituted = MutationEvidence::new(
        mutation_id("mutation.wrong-primary"),
        MutationSource::control_stimulus(
            control_id("wrong-primary"),
            b"canonical wrong-primary stimulus",
        ),
        EvidenceDigest::from_bytes(b"a different primary observation"),
        MutationOutcome::Caught,
    )
    .unwrap();

    let error = mapping
        .with_negative_control(
            &run,
            control_id("wrong-primary"),
            substituted,
            artifact("wrong-primary"),
            targets(),
        )
        .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::MutationOracleInputMismatch { mapping_index: 0 }
    )));
}

#[test]
fn control_stimulus_cannot_be_relabelled_as_another_control() {
    let run = unbound_run("control-stimulus-binding");
    let mapping = unbound_mapping(&run);
    let substituted = MutationEvidence::new(
        mutation_id("known-bad"),
        MutationSource::control_stimulus(
            control_id("different-control"),
            b"canonical stimulus for different-control",
        ),
        mapping.observation_digest().clone(),
        MutationOutcome::Caught,
    )
    .unwrap();

    let error = mapping
        .with_negative_control(
            &run,
            control_id("known-bad"),
            substituted,
            artifact("relabelled-control"),
            targets(),
        )
        .unwrap_err();
    assert!(has_issue(&error, |issue| matches!(
        issue,
        EvidenceIssue::MutationSourceMismatch { mapping_index: 0 }
    )));
}

#[test]
fn every_declared_control_must_be_evidenced_exactly_once() {
    let mut requirement = catalog_requirement("test.mapping.plural-controls");
    requirement.negative_controls = vec![
        negative_control("wrong-sign", "mutation.wrong-sign", "independent-model"),
        negative_control(
            "wrong-magnitude",
            "mutation.wrong-magnitude",
            "independent-model",
        ),
    ];
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();
    let run = catalog_run("plural-controls", &catalog);

    let detected = with_control(
        &run,
        with_control(
            &run,
            catalog_mapping(&run, &catalog.requirements[0], 0),
            "wrong-sign",
            "mutation.wrong-sign",
            MutationOutcome::Caught,
        ),
        "wrong-magnitude",
        "mutation.wrong-magnitude",
        MutationOutcome::Caught,
    );
    assert_eq!(
        assessed_outcome(&catalog, &run, detected.clone()),
        ValidationOutcome::Passed
    );

    let missing = with_control(
        &run,
        catalog_mapping(&run, &catalog.requirements[0], 0),
        "wrong-sign",
        "mutation.wrong-sign",
        MutationOutcome::Caught,
    );
    assert_eq!(
        assessed_outcome(&catalog, &run, missing),
        ValidationOutcome::NotRun
    );

    let wrong_mutation = with_control(
        &run,
        with_control(
            &run,
            catalog_mapping(&run, &catalog.requirements[0], 0),
            "wrong-sign",
            "mutation.substituted",
            MutationOutcome::Caught,
        ),
        "wrong-magnitude",
        "mutation.wrong-magnitude",
        MutationOutcome::Caught,
    );
    assert_eq!(
        assessed_outcome(&catalog, &run, wrong_mutation),
        ValidationOutcome::Disputed
    );

    let extra = with_control(
        &run,
        detected,
        "undeclared-control",
        "mutation.undeclared-control",
        MutationOutcome::Caught,
    );
    assert_eq!(
        assessed_outcome(&catalog, &run, extra),
        ValidationOutcome::Disputed
    );

    for (outcome, expected) in [
        (MutationOutcome::Survived, ValidationOutcome::Failed),
        (MutationOutcome::Timeout, ValidationOutcome::NotRun),
        (MutationOutcome::Unviable, ValidationOutcome::Disputed),
    ] {
        let mapping = with_control(
            &run,
            with_control(
                &run,
                catalog_mapping(&run, &catalog.requirements[0], 0),
                "wrong-sign",
                "mutation.wrong-sign",
                outcome,
            ),
            "wrong-magnitude",
            "mutation.wrong-magnitude",
            MutationOutcome::Caught,
        );
        assert_eq!(assessed_outcome(&catalog, &run, mapping), expected);
    }
}

#[test]
fn control_detection_cannot_be_borrowed_from_another_named_oracle() {
    let mut requirement = catalog_requirement("test.mapping.control-oracle-binding");
    requirement.oracles.push(Oracle {
        id: oracle_id("alternate-model"),
        class: OracleClass::StateTransition,
        independence: OracleIndependence::IndependentlyDerived,
        strength: OracleStrength::Independent,
        boundary: VerificationBoundary::IndependentReference,
        description: "A second independent state-transition model.".to_owned(),
    });
    requirement.evidence.push(RequiredEvidence {
        id: evidence_id("evidence.control-oracle-alternate"),
        oracle_id: oracle_id("alternate-model"),
        environment: "unit-test".to_owned(),
        required: false,
    });
    requirement.negative_controls = vec![negative_control(
        "wrong-oracle",
        "mutation.wrong-oracle",
        "independent-model",
    )];
    let catalog = complete_catalog(requirement);
    catalog.validate().unwrap();
    let run = catalog_run("control-oracle-binding", &catalog);
    let declared_primary = catalog_mapping(&run, &catalog.requirements[0], 0);
    let alternate_primary = catalog_mapping(&run, &catalog.requirements[0], 1);
    let borrowed_control = with_control(
        &run,
        alternate_primary,
        "wrong-oracle",
        "mutation.wrong-oracle",
        MutationOutcome::Caught,
    );

    assert_eq!(
        catalog
            .assess(&EvidenceBundle::new(run, vec![declared_primary, borrowed_control]).unwrap())
            .unwrap()
            .requirements[0]
            .outcome,
        ValidationOutcome::Disputed
    );
}

fn catalog_requirement(id: &str) -> Requirement {
    Requirement {
        id: requirement_id(id),
        statement: "A critical control-policy fixture.".to_owned(),
        criticality: RequirementCriticality::Critical,
        sources: vec![trusted_source(id)],
        oracles: vec![Oracle {
            id: oracle_id("independent-model"),
            class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            strength: OracleStrength::Independent,
            boundary: VerificationBoundary::IndependentReference,
            description: "A separately encoded reference model.".to_owned(),
        }],
        evidence: vec![RequiredEvidence {
            id: evidence_id(&format!("evidence.{}", id.replace('.', "-"))),
            oracle_id: oracle_id("independent-model"),
            environment: "unit-test".to_owned(),
            required: true,
        }],
        negative_controls: Vec::new(),
    }
}

fn complete_catalog(requirement: Requirement) -> ValidationCatalog {
    ValidationCatalog {
        scope: "negative-control policy fixture".to_owned(),
        completeness: CatalogCompleteness::Complete {
            inventory: RequirementInventory {
                provenance: trusted_source("catalog"),
                expected_requirement_ids: vec![requirement.id.clone()],
            },
        },
        requirements: vec![requirement],
    }
}

fn trusted_source(locator: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "acacia-validation tests".to_owned(),
        revision: "fixture".to_owned(),
        document: "negative_control_tests.rs".to_owned(),
        locator: locator.to_owned(),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition: SourceDisposition::Accepted,
    }
}

fn catalog_run(invocation: &str, catalog: &ValidationCatalog) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"catalog source"),
        "acacia-validation-tests",
        "unit-test",
        crate::provenance::test_run_provenance_with_catalog(catalog.digest().unwrap()),
    )
    .unwrap()
}

fn unbound_run(invocation: &str) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"unbound source"),
        "acacia-validation-tests",
        "unit-test",
        crate::provenance::test_run_provenance(),
    )
    .unwrap()
}

fn catalog_mapping(
    run: &RunIdentity,
    requirement: &Requirement,
    definition_index: usize,
) -> EvidenceMapping {
    let definition = &requirement.evidence[definition_index];
    EvidenceMapping::new(
        run,
        EvidenceSubject::new(
            definition.id.clone(),
            requirement.id.clone(),
            definition.oracle_id.clone(),
            definition.environment.clone(),
        )
        .unwrap(),
        ValidationOutcome::Passed,
        artifact(definition.id.as_str()),
        targets(),
    )
    .unwrap()
}

fn unbound_mapping(run: &RunIdentity) -> EvidenceMapping {
    EvidenceMapping::new(
        run,
        EvidenceSubject::new(
            evidence_id("evidence.negative-controls"),
            requirement_id("test.evidence.negative-controls"),
            oracle_id("independent-model"),
            "unit-test",
        )
        .unwrap(),
        ValidationOutcome::Passed,
        artifact("primary"),
        targets(),
    )
    .unwrap()
}

fn with_control(
    run: &RunIdentity,
    mapping: EvidenceMapping,
    control: &str,
    mutation: &str,
    outcome: MutationOutcome,
) -> EvidenceMapping {
    let mutation = control_mutation(&mapping, control, mutation, outcome);
    mapping
        .with_negative_control(
            run,
            control_id(control),
            mutation,
            artifact(control),
            targets(),
        )
        .unwrap()
}

fn control_mutation(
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

fn negative_control(id: &str, mutation: &str, oracle: &str) -> NegativeControl {
    NegativeControl {
        id: control_id(id),
        oracle_id: oracle_id(oracle),
        mutation_id: mutation_id(mutation),
        mutation: format!("apply {mutation}"),
        expected_detection: format!("{oracle} rejects {mutation}"),
    }
}

fn assessed_outcome(
    catalog: &ValidationCatalog,
    run: &RunIdentity,
    mapping: EvidenceMapping,
) -> ValidationOutcome {
    catalog
        .assess(&EvidenceBundle::new(run.clone(), vec![mapping]).unwrap())
        .unwrap()
        .requirements[0]
        .outcome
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

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).unwrap()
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

fn has_issue(
    error: &crate::EvidenceValidationError,
    predicate: impl Fn(&EvidenceIssue) -> bool,
) -> bool {
    error.issues().iter().any(predicate)
}
