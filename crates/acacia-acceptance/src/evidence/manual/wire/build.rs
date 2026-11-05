use std::path::{Component, Path};

use acacia_validation::{EvidenceDigest, RunIdentity};

use crate::{FixtureIdentity, ScenarioExecutionId};

use super::{
    ManualWireDocument, SCHEMA_ID, WireArtifact, WireBinding, WireCompletion,
    WireExecutionIdentity, WireFixture, WireFixtureFile, WireJudgmentCounts, WireManualJudgment,
    WireRecord, WireReview, WireReviewerIdentityBasis, WireRun, WireScenario,
    WireScenarioAuthority, WireScenarioMetadata, WireSubject, WireTarget, binding_digest,
    scenario_digest,
};
use crate::evidence::manual::{
    ManualJudgment, ManualPayloadInput, ManualRunInput, manual_subject_digest,
};

impl ManualWireDocument {
    pub(in crate::evidence::manual) fn payload_digest(
        input: ManualPayloadInput<'_>,
    ) -> Result<EvidenceDigest, String> {
        let records = build_payload(input)?;
        let payload_bytes = crate::evidence::format::encode_canonical_document(&records)
            .map_err(|error| error.to_string())?;
        Ok(EvidenceDigest::from_bytes(&payload_bytes))
    }

    pub(in crate::evidence::manual) fn from_reviewed(
        payload_input: ManualPayloadInput<'_>,
        run_input: ManualRunInput<'_>,
    ) -> Result<Self, String> {
        let mut records = build_payload(payload_input)?;
        let payload_bytes = crate::evidence::format::encode_canonical_document(&records)
            .map_err(|error| error.to_string())?;
        let payload_digest = EvidenceDigest::from_bytes(&payload_bytes);
        let run = RunIdentity::new(
            run_input.invocation_id,
            payload_digest.clone(),
            run_input.executor,
            run_input.environment,
            run_input.provenance.clone(),
        )
        .map_err(|error| format!("invalid manual run identity: {error}"))?;
        let run_record = WireRecord::Run {
            run: WireRun {
                run_digest: run.id().clone(),
                invocation_id: run.invocation_id().to_owned(),
                payload_digest: run.subject_digest().clone(),
                executor: run.executor().to_owned(),
                environment: run.environment().to_owned(),
                provenance: run.provenance().clone(),
            },
        };
        let run_bytes =
            crate::evidence::format::encode_canonical_document(std::slice::from_ref(&run_record))
                .map_err(|error| error.to_string())?;
        records.push(run_record);
        records.push(WireRecord::Binding {
            binding: WireBinding {
                payload_digest,
                run_digest: run.id().clone(),
                binding_digest: binding_digest(&payload_bytes, &run_bytes),
            },
        });
        let document = Self { records };
        document.validate()?;
        Ok(document)
    }
}

fn build_payload(input: ManualPayloadInput<'_>) -> Result<Vec<WireRecord>, String> {
    let fixture_inventory_digest = crate::fixture_inventory_digest(input.fixtures)
        .map_err(|error| format!("invalid manual fixture inventory: {error}"))?;
    let wire_target = WireTarget {
        automation: input.target.automation().as_str().to_owned(),
        environment: input.target.environment().as_str().to_owned(),
        platform_target: input
            .target
            .platform_target()
            .map(|target| target.as_str().to_owned()),
    };
    let subject = WireSubject {
        target: wire_target.clone(),
        closed_catalog_digest: input.reviewed.catalog_digest().clone(),
        feature_corpus_digest: input.reviewed.digest().clone(),
        fixture_inventory_digest: fixture_inventory_digest.clone(),
        repository_revision: input.repository_revision.to_owned(),
        subject_digest: manual_subject_digest(
            input.target,
            input.reviewed.catalog_digest(),
            input.reviewed.digest(),
            &fixture_inventory_digest,
            input.repository_revision,
        ),
    };
    let review = WireReview {
        reviewer_identity: input.reviewer_identity.to_owned(),
        identity_basis: WireReviewerIdentityBasis::AssertedProvenance,
        procedure: input.procedure.to_owned(),
    };
    let artifact = WireArtifact {
        locator: input.artifact_locator.to_owned(),
        media_type: input.artifact_media_type.to_owned(),
        byte_length: u64::try_from(input.artifact_content.len())
            .map_err(|_| "manual judgment artifact is larger than u64".to_owned())?,
        content_digest: input.artifact_digest.clone(),
        content_base64: crate::evidence::format::encode_canonical_base64(input.artifact_content),
    };
    let mut records = vec![
        WireRecord::Schema {
            schema: SCHEMA_ID.to_owned(),
        },
        WireRecord::Subject {
            subject: subject.clone(),
        },
        WireRecord::Review { review },
        WireRecord::Artifact { artifact },
    ];
    let mut scenario_digests = Vec::with_capacity(input.judgments.len());
    let mut conforms = 0_u64;
    let mut does_not_conform = 0_u64;
    for judgment in input.judgments {
        let scenario = scenario_from_reviewed(
            input,
            judgment.execution_id(),
            judgment.judgment(),
            &subject,
        )?;
        match judgment.judgment() {
            ManualJudgment::Conforms => conforms += 1,
            ManualJudgment::DoesNotConform => does_not_conform += 1,
        }
        let digest = scenario_digest(&scenario)?;
        scenario_digests.push(digest.clone());
        records.push(WireRecord::Scenario {
            scenario_digest: digest,
            scenario: Box::new(scenario),
        });
    }
    records.push(WireRecord::Completion {
        completion: WireCompletion {
            scenario_digests,
            counts: WireJudgmentCounts {
                selected: u64::try_from(input.judgments.len())
                    .map_err(|_| "manual judgment count exceeds u64".to_owned())?,
                conforms,
                does_not_conform,
            },
        },
    });
    Ok(records)
}

fn scenario_from_reviewed(
    input: ManualPayloadInput<'_>,
    execution_id: &ScenarioExecutionId,
    judgment: ManualJudgment,
    subject: &WireSubject,
) -> Result<WireScenario, String> {
    let authority = input.reviewed.evidence_authority(execution_id)?;
    let metadata = authority.metadata();
    let policy = authority.policy();
    let case_row_ordinal = match execution_id.case_id() {
        Some(case_id) => Some(
            metadata
                .cases
                .iter()
                .find(|case| case.case_id() == case_id)
                .ok_or_else(|| {
                    format!("manual execution `{execution_id}` has no reviewed case row")
                })
                .and_then(|case| {
                    u64::try_from(case.row_ordinal())
                        .map_err(|_| "manual case row ordinal exceeds u64".to_owned())
                })?,
        ),
        None => None,
    };
    let fixture = input
        .fixtures
        .get(execution_id.scenario_id().as_str())
        .ok_or_else(|| format!("manual execution `{execution_id}` has no resolved fixture"))?;
    Ok(WireScenario {
        metadata: WireScenarioMetadata {
            execution: WireExecutionIdentity {
                scenario_id: execution_id.scenario_id().as_str().to_owned(),
                case_id: execution_id
                    .case_id()
                    .map(|case_id| case_id.as_str().to_owned()),
            },
            case_row_ordinal,
            reviewed_source_path: canonical_relative_path(authority.reviewed_source_path())?,
            source_line: u64::try_from(metadata.source_line)
                .map_err(|_| "manual scenario source line exceeds u64".to_owned())?,
            feature: metadata.feature.clone(),
            scenario: metadata.scenario.clone(),
            requirement_id: metadata.requirement_id.clone(),
            criticality: metadata.criticality,
            oracle_class: metadata.oracle_class,
            oracle_independence: metadata.oracle_independence,
            automation: metadata.automation.as_str().to_owned(),
            environment: metadata.environment.as_str().to_owned(),
            platform_target: metadata
                .platform_target
                .map(|target| target.as_str().to_owned()),
            clock: metadata.clock.evidence_field(),
            randomness: metadata.randomness.evidence_field(),
            adapters: metadata
                .adapters
                .iter()
                .map(|adapter| adapter.as_str().to_owned())
                .collect(),
            capabilities: metadata
                .capabilities
                .iter()
                .map(|capability| capability.as_str().to_owned())
                .collect(),
        },
        authority: WireScenarioAuthority {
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
            catalog_digest: subject.closed_catalog_digest.clone(),
            policy_digest: policy.digest(),
            review_status: authority.review_status().as_str().to_owned(),
            reviewed_source_digest: authority.reviewed_source_digest().clone(),
            feature_corpus_digest: authority.feature_corpus_digest().clone(),
            fixture_inventory_digest: subject.fixture_inventory_digest.clone(),
            authority_digest: authority.digest().clone(),
        },
        fixture: fixture_from_identity(fixture)?,
        judgment: match judgment {
            ManualJudgment::Conforms => WireManualJudgment::Conforms,
            ManualJudgment::DoesNotConform => WireManualJudgment::DoesNotConform,
        },
    })
}

fn fixture_from_identity(fixture: &FixtureIdentity) -> Result<WireFixture, String> {
    Ok(WireFixture {
        name: fixture.name.clone(),
        source_kind: fixture.source_kind.as_str().to_owned(),
        content_digest: fixture.content_digest.clone(),
        files: fixture
            .files
            .iter()
            .map(|file| {
                Ok(WireFixtureFile {
                    relative_path: file.relative_path.clone(),
                    permission_mode: file.permission_mode,
                    byte_length: file.byte_length,
                    content_digest: file.content_digest.clone(),
                    contents_base64: crate::evidence::format::encode_canonical_base64(
                        &file.contents,
                    ),
                })
            })
            .collect::<Result<Vec<_>, String>>()?,
    })
}

fn canonical_relative_path(path: &Path) -> Result<String, String> {
    let components = path
        .components()
        .map(|component| match component {
            Component::Normal(value) => value
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| "manual reviewed source path must be UTF-8".to_owned()),
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => {
                Err("manual reviewed source path must be canonical and relative".to_owned())
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    if components.is_empty() {
        return Err("manual reviewed source path must not be empty".to_owned());
    }
    Ok(components.join("/"))
}
