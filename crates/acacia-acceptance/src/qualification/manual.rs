use std::collections::BTreeMap;

use acacia_validation::EvidenceDigest;

use crate::{
    AutomationMode, FixtureIdentity, ManualEvidenceSubmission, ReviewedFeatureCorpus,
    ScenarioReviewStatus,
    evidence::{ManualQualificationProjection, manual_subject_digest},
    fixture_inventory_digest,
};

use super::{
    AcceptanceQualification, AcceptanceQualificationError, catalog_from_metadata, invalid_input,
    report_mapping::evidence_from_manual_projection, repository::TrustedRepository,
    require_exact_named_digest, require_fixture_inventory, require_nonempty,
};

pub fn qualify_manual_evidence(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submission: &ManualEvidenceSubmission,
    repository_revision: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let metadata = reviewed.metadata();
    let scenario_catalog = reviewed.catalog();
    require_nonempty(repository_revision, "repository revision")?;
    if metadata.is_empty() {
        return Err(invalid_input(
            "manual qualification requires validated scenario metadata".to_owned(),
        ));
    }
    let repository = TrustedRepository::open(reviewed)?;
    repository.require_complete_inventory(metadata, scenario_catalog)?;
    catalog_from_metadata(
        &repository,
        scenario_catalog,
        metadata,
        repository_revision,
        None,
    )?
    .validate()?;
    require_fixture_inventory(reviewed, fixtures)?;
    let fixture_digest =
        fixture_inventory_digest(fixtures).map_err(|error| invalid_input(error.to_string()))?;
    let view = submission.qualification_view();
    let projection = view.evidence;
    let target = projection.subject.target;
    if target.automation() != AutomationMode::Manual {
        return Err(invalid_input(
            "manual qualification requires a manual evidence target".to_owned(),
        ));
    }
    let selected = metadata
        .iter()
        .filter(|scenario| target.matches(scenario))
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(invalid_input(format!(
            "manual evidence declares unauthored execution target `{target}`"
        )));
    }
    if selected.iter().any(|scenario| {
        scenario_catalog
            .entries()
            .iter()
            .find(|entry| entry.scenario_id() == &scenario.scenario_id)
            .is_some_and(|entry| entry.review_status() == ScenarioReviewStatus::Disputed)
    }) {
        return Err(invalid_input(format!(
            "manual target `{target}` contains disputed contracts that human judgments cannot \
             resolve"
        )));
    }
    let catalog = catalog_from_metadata(
        &repository,
        scenario_catalog,
        &selected,
        repository_revision,
        Some(target),
    )?;
    catalog.validate()?;
    validate_subject(reviewed, projection, repository_revision, &fixture_digest)?;
    validate_run(
        projection,
        repository_revision,
        catalog.digest()?,
        &fixture_digest,
    )?;
    let evidence = evidence_from_manual_projection(
        reviewed,
        &selected,
        fixtures,
        projection,
        view.canonical_bytes,
    )?;
    let assessment = catalog.assess(&evidence)?;
    let outcome = assessment.outcome();
    Ok(AcceptanceQualification {
        target,
        catalog,
        evidence,
        assessment,
        outcome,
    })
}

fn validate_subject(
    reviewed: &ReviewedFeatureCorpus,
    projection: &ManualQualificationProjection,
    repository_revision: &str,
    fixture_digest: &EvidenceDigest,
) -> Result<(), AcceptanceQualificationError> {
    let expected_subject_digest = manual_subject_digest(
        projection.subject.target,
        reviewed.catalog_digest(),
        reviewed.digest(),
        fixture_digest,
        repository_revision,
    );
    let subject_matches = projection.subject.closed_catalog_digest == *reviewed.catalog_digest()
        && projection.subject.feature_corpus_digest == *reviewed.digest()
        && projection.subject.fixture_inventory_digest == *fixture_digest
        && projection.subject.repository_revision == repository_revision
        && projection.subject.subject_digest == expected_subject_digest;
    if subject_matches {
        Ok(())
    } else {
        Err(invalid_input(
            "canonical manual subject differs from current qualification authority".to_owned(),
        ))
    }
}

fn validate_run(
    projection: &ManualQualificationProjection,
    repository_revision: &str,
    formal_catalog_digest: EvidenceDigest,
    fixture_digest: &EvidenceDigest,
) -> Result<(), AcceptanceQualificationError> {
    let run = &projection.run;
    if run.subject_digest() != &projection.payload_digest
        || projection.binding_run_digest != *run.id()
        || run.environment() != projection.subject.target.environment().as_str()
    {
        return Err(invalid_input(
            "canonical manual run does not bind its exact payload and execution target".to_owned(),
        ));
    }
    let provenance = run.provenance();
    if provenance.repository().commit().as_str() != repository_revision {
        return Err(invalid_input(
            "manual run repository commit differs from qualification revision".to_owned(),
        ));
    }
    if provenance.catalog_digest() != &formal_catalog_digest {
        return Err(invalid_input(
            "manual run provenance binds a stale formal target catalog".to_owned(),
        ));
    }
    require_exact_named_digest(
        provenance.fixture_digests(),
        "fixture-inventory",
        fixture_digest,
        "manual run provenance",
        "fixture",
    )?;
    require_exact_named_digest(
        provenance.log_digests(),
        "acceptance-report",
        &projection.payload_digest,
        "manual run provenance",
        "payload",
    )
}
