use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, NegativeControlId, OracleClass, OracleId,
    OracleIndependence, RequirementCriticality, RequirementId, RunProvenance,
};
use serde::{Deserialize, Serialize};

use super::projection::ManualQualificationProjection;

mod build;
mod project;
mod validate;

const SCHEMA_ID: &str = "acacia-acceptance-manual-evidence/canonical-ndjson";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireTarget {
    automation: String,
    environment: String,
    platform_target: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireSubject {
    target: WireTarget,
    closed_catalog_digest: EvidenceDigest,
    feature_corpus_digest: EvidenceDigest,
    fixture_inventory_digest: EvidenceDigest,
    repository_revision: String,
    subject_digest: EvidenceDigest,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum WireReviewerIdentityBasis {
    AssertedProvenance,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireReview {
    reviewer_identity: String,
    identity_basis: WireReviewerIdentityBasis,
    procedure: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireArtifact {
    locator: String,
    media_type: String,
    byte_length: u64,
    content_digest: EvidenceDigest,
    content_base64: String,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct WireExecutionIdentity {
    scenario_id: String,
    case_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireScenarioMetadata {
    execution: WireExecutionIdentity,
    case_row_ordinal: Option<u64>,
    reviewed_source_path: String,
    source_line: u64,
    feature: String,
    scenario: String,
    requirement_id: RequirementId,
    criticality: RequirementCriticality,
    oracle_class: OracleClass,
    oracle_independence: OracleIndependence,
    automation: String,
    environment: String,
    platform_target: Option<String>,
    clock: String,
    randomness: String,
    adapters: Vec<String>,
    capabilities: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireScenarioAuthority {
    evidence_id: EvidenceDefinitionId,
    oracle_id: OracleId,
    oracle_observation_ids: Vec<String>,
    negative_control_ids: Vec<NegativeControlId>,
    catalog_digest: EvidenceDigest,
    policy_digest: EvidenceDigest,
    review_status: String,
    reviewed_source_digest: EvidenceDigest,
    feature_corpus_digest: EvidenceDigest,
    fixture_inventory_digest: EvidenceDigest,
    authority_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireFixtureFile {
    relative_path: String,
    permission_mode: u32,
    byte_length: u64,
    content_digest: EvidenceDigest,
    contents_base64: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireFixture {
    name: String,
    source_kind: String,
    content_digest: EvidenceDigest,
    files: Vec<WireFixtureFile>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum WireManualJudgment {
    Conforms,
    DoesNotConform,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireScenario {
    metadata: WireScenarioMetadata,
    authority: WireScenarioAuthority,
    fixture: WireFixture,
    judgment: WireManualJudgment,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireJudgmentCounts {
    selected: u64,
    conforms: u64,
    does_not_conform: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireCompletion {
    scenario_digests: Vec<EvidenceDigest>,
    counts: WireJudgmentCounts,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireRun {
    run_digest: EvidenceDigest,
    invocation_id: String,
    payload_digest: EvidenceDigest,
    executor: String,
    environment: String,
    provenance: RunProvenance,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WireBinding {
    payload_digest: EvidenceDigest,
    run_digest: EvidenceDigest,
    binding_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "record", rename_all = "kebab-case", deny_unknown_fields)]
enum WireRecord {
    Schema {
        schema: String,
    },
    Subject {
        subject: WireSubject,
    },
    Review {
        review: WireReview,
    },
    Artifact {
        artifact: WireArtifact,
    },
    Scenario {
        scenario_digest: EvidenceDigest,
        scenario: Box<WireScenario>,
    },
    Completion {
        completion: WireCompletion,
    },
    Run {
        run: WireRun,
    },
    Binding {
        binding: WireBinding,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ManualWireDocument {
    records: Vec<WireRecord>,
}

impl ManualWireDocument {
    pub(super) fn parse(source: &[u8]) -> Result<Self, String> {
        let records = crate::evidence::format::decode_canonical_document(source)
            .map_err(|error| error.to_string())?;
        let document = Self { records };
        document.validate()?;
        Ok(document)
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        crate::evidence::format::encode_canonical_document(&self.records)
            .map_err(|error| error.to_string())
    }

    pub(super) fn semantic_projection(&self) -> Result<ManualQualificationProjection, String> {
        project::semantic_projection(self)
    }

    fn parts(&self) -> Result<WireParts<'_>, String> {
        let [
            WireRecord::Schema { schema },
            WireRecord::Subject { subject },
            WireRecord::Review { review },
            WireRecord::Artifact { artifact },
            middle @ ..,
        ] = self.records.as_slice()
        else {
            return Err(
                "manual document must begin with schema, subject, review, and artifact records"
                    .to_owned(),
            );
        };
        if schema != SCHEMA_ID {
            return Err(format!(
                "unknown canonical manual evidence schema `{schema}`"
            ));
        }
        if middle.len() < 4 {
            return Err(
                "manual document requires scenarios, completion, run, and binding".to_owned(),
            );
        }
        let completion_offset = middle.len() - 3;
        let scenario_records = &middle[..completion_offset];
        if scenario_records.is_empty() {
            return Err("canonical manual evidence contains no scenarios".to_owned());
        }
        let mut scenarios = Vec::with_capacity(scenario_records.len());
        for record in scenario_records {
            let WireRecord::Scenario {
                scenario_digest,
                scenario,
            } = record
            else {
                return Err("non-scenario manual record appears before completion".to_owned());
            };
            scenarios.push((scenario_digest, scenario.as_ref()));
        }
        let [
            WireRecord::Completion { completion },
            WireRecord::Run { run },
            WireRecord::Binding { binding },
        ] = &middle[completion_offset..]
        else {
            return Err("manual document must end with completion, run, then binding".to_owned());
        };
        Ok(WireParts {
            subject,
            review,
            artifact,
            scenarios,
            completion,
            run,
            binding,
            run_index: self.records.len() - 2,
        })
    }

    #[cfg(test)]
    pub(super) fn synthesize_outline_cases(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let parts = self.parts()?;
        if parts.scenarios.len() != 1 {
            return Err("outline synthesis requires one ordinary scenario".to_owned());
        }
        let original = parts.scenarios[0].1;
        if original.metadata.execution.case_id.is_some() {
            return Err("outline synthesis requires an ordinary scenario".to_owned());
        }
        let mut first = WireScenario::clone(original);
        first.metadata.execution.case_id = Some("first-case".to_owned());
        first.metadata.case_row_ordinal = Some(1);
        first.judgment = WireManualJudgment::Conforms;
        let first_execution = validate::parsed_execution(&first.metadata.execution)?;
        let first_authority_digest = validate::authority_digest(&first, &first_execution);
        first.authority.authority_digest = first_authority_digest;
        let first_digest = scenario_digest(&first)?;

        let mut second = WireScenario::clone(original);
        second.metadata.execution.case_id = Some("second-case".to_owned());
        second.metadata.case_row_ordinal = Some(2);
        second.judgment = WireManualJudgment::DoesNotConform;
        let second_execution = validate::parsed_execution(&second.metadata.execution)?;
        let second_authority_digest = validate::authority_digest(&second, &second_execution);
        second.authority.authority_digest = second_authority_digest;
        let second_digest = scenario_digest(&second)?;

        let mut records = self.records[..4].to_vec();
        records.push(WireRecord::Scenario {
            scenario_digest: first_digest.clone(),
            scenario: Box::new(first),
        });
        records.push(WireRecord::Scenario {
            scenario_digest: second_digest.clone(),
            scenario: Box::new(second),
        });
        records.push(WireRecord::Completion {
            completion: WireCompletion {
                scenario_digests: vec![first_digest, second_digest],
                counts: WireJudgmentCounts {
                    selected: 2,
                    conforms: 1,
                    does_not_conform: 1,
                },
            },
        });
        let payload_bytes = crate::evidence::format::encode_canonical_document(&records)
            .map_err(|error| error.to_string())?;
        let payload_digest = EvidenceDigest::from_bytes(&payload_bytes);
        let original_run = validate::decoded_run(parts.run)?;
        let run = acacia_validation::RunIdentity::new(
            original_run.invocation_id(),
            payload_digest.clone(),
            original_run.executor(),
            original_run.environment(),
            original_run.provenance().clone(),
        )
        .map_err(|error| format!("synthesize outline run identity: {error}"))?;
        let run_record = WireRecord::Run {
            run: WireRun {
                run_digest: run.id().clone(),
                invocation_id: run.invocation_id().to_owned(),
                payload_digest: payload_digest.clone(),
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
        document.encode()
    }
}

struct WireParts<'a> {
    subject: &'a WireSubject,
    review: &'a WireReview,
    artifact: &'a WireArtifact,
    scenarios: Vec<(&'a EvidenceDigest, &'a WireScenario)>,
    completion: &'a WireCompletion,
    run: &'a WireRun,
    binding: &'a WireBinding,
    run_index: usize,
}

fn scenario_digest(scenario: &WireScenario) -> Result<EvidenceDigest, String> {
    serde_json::to_vec(scenario)
        .map(|bytes| EvidenceDigest::from_bytes(&bytes))
        .map_err(|error| format!("serialize canonical manual scenario: {error}"))
}

fn binding_digest(payload: &[u8], run: &[u8]) -> EvidenceDigest {
    let mut bytes = Vec::new();
    for value in [
        b"acacia-acceptance-manual-evidence-binding".as_slice(),
        payload,
        run,
    ] {
        bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
        bytes.extend_from_slice(value);
    }
    EvidenceDigest::from_bytes(&bytes)
}
