use crate::{
    EvidenceArtifact, EvidenceBundle, EvidenceDigest, EvidenceMapping, EvidenceSubject,
    MutationEvidence, MutationOutcome, MutationSource, RunIdentity, SourceAuthority,
    TargetCardinality, ValidationCatalog, ValidationOutcome, representative_catalog,
};

#[test]
fn representative_seed_is_valid_but_cannot_claim_complete_scope() {
    let catalog = representative_catalog("test-spec-revision");
    catalog.validate().unwrap();
    assert!(!catalog.completeness.is_complete());
    assert!(catalog.requirements.iter().all(|requirement| {
        requirement
            .sources
            .iter()
            .all(|source| source.authority == SourceAuthority::UntrustedCandidate)
    }));

    let assessments = catalog
        .requirements
        .iter()
        .map(|requirement| {
            let independent_oracle = requirement
                .oracles
                .iter()
                .find(|oracle| oracle.independence.is_independent())
                .unwrap();
            let definition = requirement
                .evidence
                .iter()
                .find(|evidence| evidence.oracle_id == independent_oracle.id)
                .unwrap();
            let run = evidence_run_in_environment(
                requirement.id.as_str(),
                &catalog,
                &definition.environment,
            );
            let mut mapping = EvidenceMapping::new(
                &run,
                EvidenceSubject::new(
                    definition.id.clone(),
                    requirement.id.clone(),
                    independent_oracle.id.clone(),
                    definition.environment.clone(),
                )
                .unwrap(),
                ValidationOutcome::Passed,
                artifact(requirement.id.as_str()),
                targets(),
            )
            .unwrap();
            for control in &requirement.negative_controls {
                let mutation = MutationEvidence::new(
                    control.mutation_id.clone(),
                    MutationSource::control_stimulus(
                        control.id.clone(),
                        control.mutation.as_bytes(),
                    ),
                    mapping.observation_digest().clone(),
                    MutationOutcome::Caught,
                )
                .unwrap();
                mapping = mapping
                    .with_negative_control(
                        &run,
                        control.id.clone(),
                        mutation,
                        artifact(control.id.as_str()),
                        targets(),
                    )
                    .unwrap()
            }
            catalog
                .assess(&EvidenceBundle::new(run, vec![mapping]).unwrap())
                .unwrap()
        })
        .collect::<Vec<_>>();

    for (requirement, assessment) in catalog.requirements.iter().zip(&assessments) {
        assert_eq!(
            assessment
                .requirements
                .iter()
                .find(|candidate| candidate.requirement_id == requirement.id)
                .unwrap()
                .outcome,
            ValidationOutcome::Passed
        );
        assert_eq!(assessment.outcome(), ValidationOutcome::NotRun);
        assert!(!assessment.qualifies_scope());
    }
}

fn evidence_run_in_environment(
    invocation: &str,
    catalog: &ValidationCatalog,
    environment: &str,
) -> RunIdentity {
    RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"test source tree"),
        "acacia-validation-tests",
        environment,
        crate::provenance::test_run_provenance_with_catalog(catalog.digest().unwrap()),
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
