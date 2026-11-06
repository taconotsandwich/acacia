use std::path::PathBuf;

use crate::ScenarioReviewStatus;
use crate::evidence::ObservationId;

use super::{
    ManualWireDocument, WireManualJudgment,
    validate::{
        decoded_artifact, decoded_fixture, decoded_run, parsed_controls, parsed_execution,
        parsed_target,
    },
};
use crate::evidence::manual::{
    ManualJudgment, ManualReviewerIdentityBasis,
    projection::{
        ManualQualificationAuthority, ManualQualificationCounts, ManualQualificationFixture,
        ManualQualificationFixtureFile, ManualQualificationMetadata, ManualQualificationProjection,
        ManualQualificationReview, ManualQualificationScenario, ManualQualificationSubject,
    },
};

pub(super) fn semantic_projection(
    document: &ManualWireDocument,
) -> Result<ManualQualificationProjection, String> {
    document.validate()?;
    let parts = document.parts()?;
    let target = parsed_target(&parts.subject.target)?;
    let artifact = decoded_artifact(parts.artifact)?;
    let scenarios = parts
        .scenarios
        .iter()
        .map(|(digest, scenario)| {
            let execution_id = parsed_execution(&scenario.metadata.execution)?;
            let scenario_target = parsed_target(&super::WireTarget {
                automation: scenario.metadata.automation.clone(),
                environment: scenario.metadata.environment.clone(),
                platform_target: scenario.metadata.platform_target.clone(),
            })?;
            let (clock, randomness, adapters, capabilities) = parsed_controls(&scenario.metadata)?;
            let (source_kind, files) =
                decoded_fixture(&scenario.fixture, execution_id.scenario_id().as_str())?;
            let oracle_observation_ids = scenario
                .authority
                .oracle_observation_ids
                .iter()
                .map(|id| {
                    ObservationId::parse(id.clone())
                        .map_err(|error| format!("invalid manual oracle observation ID: {error}"))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(ManualQualificationScenario {
                scenario_digest: (*digest).clone(),
                metadata: ManualQualificationMetadata {
                    execution_id,
                    case_row_ordinal: scenario.metadata.case_row_ordinal,
                    reviewed_source_path: PathBuf::from(&scenario.metadata.reviewed_source_path),
                    source_line: scenario.metadata.source_line,
                    feature: scenario.metadata.feature.clone(),
                    scenario: scenario.metadata.scenario.clone(),
                    requirement_id: scenario.metadata.requirement_id.clone(),
                    criticality: scenario.metadata.criticality,
                    oracle_class: scenario.metadata.oracle_class,
                    oracle_independence: scenario.metadata.oracle_independence,
                    environment: scenario_target.environment(),
                    platform_target: scenario_target.platform_target(),
                    clock,
                    randomness,
                    adapters,
                    capabilities,
                },
                authority: ManualQualificationAuthority {
                    evidence_id: scenario.authority.evidence_id.clone(),
                    oracle_id: scenario.authority.oracle_id.clone(),
                    oracle_observation_ids,
                    negative_control_ids: scenario.authority.negative_control_ids.clone(),
                    catalog_digest: scenario.authority.catalog_digest.clone(),
                    policy_digest: scenario.authority.policy_digest.clone(),
                    review_status: ScenarioReviewStatus::Approved,
                    reviewed_source_digest: scenario.authority.reviewed_source_digest.clone(),
                    feature_corpus_digest: scenario.authority.feature_corpus_digest.clone(),
                    fixture_inventory_digest: scenario.authority.fixture_inventory_digest.clone(),
                    authority_digest: scenario.authority.authority_digest.clone(),
                },
                fixture: ManualQualificationFixture {
                    name: scenario.fixture.name.clone(),
                    source_kind,
                    content_digest: scenario.fixture.content_digest.clone(),
                    files: project_fixture_files(files),
                },
                judgment: match scenario.judgment {
                    WireManualJudgment::Conforms => ManualJudgment::Conforms,
                    WireManualJudgment::DoesNotConform => ManualJudgment::DoesNotConform,
                },
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let payload_bytes =
        crate::evidence::format::encode_canonical_document(&document.records[..parts.run_index])
            .map_err(|error| error.to_string())?;
    Ok(ManualQualificationProjection {
        subject: ManualQualificationSubject {
            target,
            closed_catalog_digest: parts.subject.closed_catalog_digest.clone(),
            feature_corpus_digest: parts.subject.feature_corpus_digest.clone(),
            fixture_inventory_digest: parts.subject.fixture_inventory_digest.clone(),
            repository_revision: parts.subject.repository_revision.clone(),
            subject_digest: parts.subject.subject_digest.clone(),
        },
        review: ManualQualificationReview {
            reviewer_identity: parts.review.reviewer_identity.clone(),
            identity_basis: ManualReviewerIdentityBasis::AssertedProvenance,
            procedure: parts.review.procedure.clone(),
        },
        artifact,
        scenarios,
        counts: ManualQualificationCounts {
            selected: parts.completion.counts.selected,
            conforms: parts.completion.counts.conforms,
            does_not_conform: parts.completion.counts.does_not_conform,
        },
        run: decoded_run(parts.run)?,
        payload_digest: acacia_validation::EvidenceDigest::from_bytes(&payload_bytes),
        binding_run_digest: parts.binding.run_digest.clone(),
        binding_digest: parts.binding.binding_digest.clone(),
    })
}

fn project_fixture_files(
    files: Vec<crate::FixtureFileIdentity>,
) -> Vec<ManualQualificationFixtureFile> {
    files
        .into_iter()
        .map(|file| ManualQualificationFixtureFile {
            relative_path: file.relative_path,
            permission_mode: file.permission_mode,
            byte_length: file.byte_length,
            content_digest: file.content_digest,
            contents: file.contents,
        })
        .collect()
}
