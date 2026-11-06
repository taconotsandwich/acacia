use acacia_validation::{EvidenceDigest, RunIdentity, RunProvenance};
use serde::{Deserialize, Serialize};

use crate::{AutomatedRunSubject, ExecutionTarget, evidence::AutomatedEvidenceReport};

use super::{
    projection::AutomatedQualificationProjection,
    scalar::{WireAutomationMode, WireTarget, usize_u64},
    scenario::{
        WireExecutionIdentity, WireScenarioAuthority, WireScenarioBody, WireScenarioOutcome,
    },
};

mod error;
pub(in crate::evidence) use error::WireDocumentError;
mod record;
pub(super) use record::WireBinding;
use record::{WireParts, WireRecord};

#[cfg(test)]
#[path = "../../../tests/evidence/format/wire/document/mod.rs"]
mod tests;

const SCHEMA_ID: &str = "acacia-acceptance-evidence/canonical-ndjson";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireSubject {
    pub(super) target: WireTarget,
    pub(super) closed_catalog_digest: EvidenceDigest,
    pub(super) executable_digest: EvidenceDigest,
    pub(super) feature_corpus_digest: EvidenceDigest,
    pub(super) fixture_inventory_digest: EvidenceDigest,
    pub(super) repository_revision: String,
    pub(super) subject_digest: EvidenceDigest,
}

impl WireSubject {
    fn from_runtime(
        report: &AutomatedEvidenceReport,
        subject: &AutomatedRunSubject,
    ) -> Result<Self, String> {
        if report.target() != subject.target() {
            return Err("report target differs from the automated run subject".to_owned());
        }
        Ok(Self {
            target: target(subject.target()),
            closed_catalog_digest: report.catalog_digest().clone(),
            executable_digest: subject.executable_digest().clone(),
            feature_corpus_digest: subject.feature_corpus_digest().clone(),
            fixture_inventory_digest: subject.fixture_inventory_digest().clone(),
            repository_revision: subject.repository_revision().to_owned(),
            subject_digest: subject.digest(),
        })
    }

    fn validate(&self) -> Result<(), String> {
        self.target.validate()?;
        if self.target.automation != WireAutomationMode::Automated {
            return Err("canonical automated evidence has a manual subject".to_owned());
        }
        if self.repository_revision.trim().is_empty()
            || self.repository_revision.trim() != self.repository_revision
            || self.repository_revision.chars().any(char::is_control)
        {
            return Err(
                "repository revision must be trimmed canonical text without controls".to_owned(),
            );
        }
        if self.expected_digest() != self.subject_digest {
            return Err("automated subject digest does not match its fields".to_owned());
        }
        Ok(())
    }

    fn expected_digest(&self) -> EvidenceDigest {
        let platform_target = self
            .target
            .platform_target
            .map_or("-", |target| target.as_str());
        let mut encoded = Vec::new();
        for value in [
            b"acacia-automated-run-subject".as_slice(),
            self.target.automation.as_str().as_bytes(),
            self.target.environment.as_str().as_bytes(),
            platform_target.as_bytes(),
            self.executable_digest.as_str().as_bytes(),
            self.feature_corpus_digest.as_str().as_bytes(),
            self.fixture_inventory_digest.as_str().as_bytes(),
            self.repository_revision.as_bytes(),
        ] {
            encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
            encoded.extend_from_slice(value);
        }
        EvidenceDigest::from_bytes(&encoded)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireOutcomeCounts {
    pub(super) selected: u64,
    pub(super) passed: u64,
    pub(super) failed: u64,
    pub(super) unavailable: u64,
    pub(super) skipped: u64,
    pub(super) disputed: u64,
}

impl WireOutcomeCounts {
    fn from_report(report: &AutomatedEvidenceReport) -> Result<Self, String> {
        let summary = report.summary();
        Ok(Self {
            selected: usize_u64(summary.selected(), "selected scenario count")
                .map_err(|error| error.to_string())?,
            passed: usize_u64(summary.passed(), "passed scenario count")
                .map_err(|error| error.to_string())?,
            failed: usize_u64(summary.failed(), "failed scenario count")
                .map_err(|error| error.to_string())?,
            unavailable: usize_u64(summary.unavailable(), "unavailable scenario count")
                .map_err(|error| error.to_string())?,
            skipped: usize_u64(summary.skipped(), "skipped scenario count")
                .map_err(|error| error.to_string())?,
            disputed: usize_u64(summary.disputed(), "disputed scenario count")
                .map_err(|error| error.to_string())?,
        })
    }

    fn from_scenarios(scenarios: &[&WireScenarioBody]) -> Result<Self, String> {
        let mut counts = Self {
            selected: u64::try_from(scenarios.len())
                .map_err(|_| "scenario count exceeds u64".to_owned())?,
            passed: 0,
            failed: 0,
            unavailable: 0,
            skipped: 0,
            disputed: 0,
        };
        for scenario in scenarios {
            match scenario.execution.outcome {
                WireScenarioOutcome::Passed => counts.passed += 1,
                WireScenarioOutcome::Failed => counts.failed += 1,
                WireScenarioOutcome::Unavailable => counts.unavailable += 1,
                WireScenarioOutcome::Skipped => counts.skipped += 1,
                WireScenarioOutcome::Disputed => counts.disputed += 1,
            }
        }
        Ok(counts)
    }

    fn validate(&self) -> Result<(), String> {
        let total = self
            .passed
            .checked_add(self.failed)
            .and_then(|value| value.checked_add(self.unavailable))
            .and_then(|value| value.checked_add(self.skipped))
            .and_then(|value| value.checked_add(self.disputed))
            .ok_or_else(|| "scenario outcome counts overflow u64".to_owned())?;
        if self.selected == 0 || total != self.selected {
            return Err("selected count does not equal the exact five outcome counts".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireRunFailure {
    pub(super) code: String,
    pub(super) diagnostic: String,
}

impl WireRunFailure {
    fn validate(&self) -> Result<(), String> {
        crate::HarnessContractCode::parse(&self.code)
            .map_err(|error| format!("invalid run failure code: {error}"))?;
        if self.diagnostic.trim().is_empty() || self.diagnostic.trim() != self.diagnostic {
            return Err("run failure diagnostic must be nonempty trimmed text".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireCompletion {
    pub(super) scenario_digests: Vec<EvidenceDigest>,
    pub(super) counts: WireOutcomeCounts,
    pub(super) run_failures: Vec<WireRunFailure>,
}

impl WireCompletion {
    fn from_report(
        report: &AutomatedEvidenceReport,
        scenario_digests: Vec<EvidenceDigest>,
    ) -> Result<Self, String> {
        let mut run_failures = report
            .run_failures()
            .iter()
            .map(|failure| WireRunFailure {
                code: failure.code().as_str().to_owned(),
                diagnostic: failure.diagnostic().to_owned(),
            })
            .collect::<Vec<_>>();
        run_failures.sort_by(|left, right| {
            (&left.code, &left.diagnostic).cmp(&(&right.code, &right.diagnostic))
        });
        Ok(Self {
            scenario_digests,
            counts: WireOutcomeCounts::from_report(report)?,
            run_failures,
        })
    }

    fn validate(&self) -> Result<(), String> {
        self.counts.validate()?;
        for failure in &self.run_failures {
            failure.validate()?;
        }
        if !self
            .run_failures
            .windows(2)
            .all(|pair| (&pair[0].code, &pair[0].diagnostic) < (&pair[1].code, &pair[1].diagnostic))
        {
            return Err("run failures must be ordered by code and diagnostic".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireRun {
    pub(super) run_digest: EvidenceDigest,
    pub(super) invocation_id: String,
    pub(super) payload_digest: EvidenceDigest,
    pub(super) executor: String,
    pub(super) environment: String,
    pub(super) provenance: RunProvenance,
}

impl WireRun {
    fn from_identity(value: &RunIdentity) -> Self {
        Self {
            run_digest: value.id().clone(),
            invocation_id: value.invocation_id().to_owned(),
            payload_digest: value.subject_digest().clone(),
            executor: value.executor().to_owned(),
            environment: value.environment().to_owned(),
            provenance: value.provenance().clone(),
        }
    }

    fn validate(&self, payload_digest: &EvidenceDigest) -> Result<(), String> {
        if &self.payload_digest != payload_digest {
            return Err("run identity does not bind the canonical payload digest".to_owned());
        }
        let provenance_json = self.provenance.encode_json();
        RunProvenance::parse_json(&provenance_json)
            .map_err(|error| format!("invalid run provenance: {error}"))?;
        let identity = RunIdentity::new(
            self.invocation_id.clone(),
            self.payload_digest.clone(),
            self.executor.clone(),
            self.environment.clone(),
            self.provenance.clone(),
        )
        .map_err(|error| format!("invalid run identity: {error}"))?;
        if identity.id() != &self.run_digest {
            return Err("run digest does not match its identity fields".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::evidence) struct CanonicalWireDocument {
    records: Vec<WireRecord>,
}

impl CanonicalWireDocument {
    pub(in crate::evidence) fn payload_digest(
        report: &AutomatedEvidenceReport,
        subject: &AutomatedRunSubject,
    ) -> Result<EvidenceDigest, WireDocumentError> {
        let payload = build_payload(report, subject)?;
        let bytes = super::super::codec::encode_document(&payload)?;
        Ok(EvidenceDigest::from_bytes(&bytes))
    }

    pub(in crate::evidence) fn from_runtime(
        report: &AutomatedEvidenceReport,
        subject: &AutomatedRunSubject,
        run: &RunIdentity,
    ) -> Result<Self, WireDocumentError> {
        let mut records = build_payload(report, subject)?;
        let payload_bytes = super::super::codec::encode_document(&records)?;
        let payload_digest = EvidenceDigest::from_bytes(&payload_bytes);
        if run.subject_digest() != &payload_digest {
            return Err(WireDocumentError::Invalid(
                "run identity subject must equal the canonical payload digest".to_owned(),
            ));
        }
        let wire_run = WireRun::from_identity(run);
        let run_record = WireRecord::Run { run: wire_run };
        let run_bytes = super::super::codec::encode_document(std::slice::from_ref(&run_record))?;
        let binding_digest = binding_digest(&payload_bytes, &run_bytes);
        records.push(run_record);
        records.push(WireRecord::Binding {
            binding: WireBinding {
                payload_digest,
                run_digest: run.id().clone(),
                binding_digest,
            },
        });
        let document = Self { records };
        document.validate()?;
        Ok(document)
    }

    pub(in crate::evidence) fn encode(&self) -> Result<Vec<u8>, WireDocumentError> {
        self.validate()?;
        super::super::codec::encode_document(&self.records).map_err(Into::into)
    }

    pub(in crate::evidence) fn parse(source: &[u8]) -> Result<Self, WireDocumentError> {
        let records = super::super::codec::decode_document(source)?;
        let document = Self { records };
        document.validate()?;
        Ok(document)
    }

    pub(in crate::evidence) fn qualification_projection(
        &self,
    ) -> Result<AutomatedQualificationProjection, WireDocumentError> {
        let parts = self.parts()?;
        AutomatedQualificationProjection::from_wire(
            parts.subject,
            parts.scenarios,
            parts.completion,
            parts.run,
            parts.binding,
        )
        .map_err(WireDocumentError::Invalid)
    }

    #[cfg(test)]
    pub(in crate::evidence) fn forge_requirement_for_qualification_test(
        &self,
        requirement_id: acacia_validation::RequirementId,
        make_run: impl FnOnce(&EvidenceDigest) -> Result<RunIdentity, String>,
    ) -> Result<(Self, RunIdentity), WireDocumentError> {
        let run_index = self.parts()?.run_index;
        let mut records = self.records[..run_index].to_vec();
        let scenario_record = records
            .iter_mut()
            .find_map(|record| match record {
                WireRecord::Scenario {
                    scenario_digest,
                    scenario,
                } => Some((scenario_digest, scenario)),
                _ => None,
            })
            .ok_or_else(|| {
                WireDocumentError::Invalid(
                    "qualification forgery requires a scenario record".to_owned(),
                )
            })?;
        let (declared_digest, scenario) = scenario_record;
        scenario.forge_requirement_for_qualification_test(requirement_id);
        *declared_digest = scenario_digest(scenario)?;

        let scenario_digests = records
            .iter()
            .filter_map(|record| match record {
                WireRecord::Scenario {
                    scenario_digest, ..
                } => Some(scenario_digest.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let completion = records
            .iter_mut()
            .find_map(|record| match record {
                WireRecord::Completion { completion } => Some(completion),
                _ => None,
            })
            .ok_or_else(|| {
                WireDocumentError::Invalid(
                    "qualification forgery requires a completion record".to_owned(),
                )
            })?;
        completion.scenario_digests = scenario_digests;

        let payload_bytes = super::super::codec::encode_document(&records)?;
        let payload_digest = EvidenceDigest::from_bytes(&payload_bytes);
        let run = make_run(&payload_digest).map_err(WireDocumentError::Invalid)?;
        if run.subject_digest() != &payload_digest {
            return Err(WireDocumentError::Invalid(
                "qualification forgery run does not bind its payload".to_owned(),
            ));
        }
        let run_record = WireRecord::Run {
            run: WireRun::from_identity(&run),
        };
        let run_bytes = super::super::codec::encode_document(std::slice::from_ref(&run_record))?;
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
        Ok((document, run))
    }

    fn validate(&self) -> Result<(), WireDocumentError> {
        let parts = self.parts()?;
        parts
            .subject
            .validate()
            .map_err(WireDocumentError::Invalid)?;
        let mut previous = None;
        let mut scenario_digests = Vec::with_capacity(parts.scenarios.len());
        for (declared_digest, scenario) in &parts.scenarios {
            scenario
                .validate(&parts.subject.target)
                .map_err(WireDocumentError::Invalid)?;
            let actual_digest = scenario_digest(scenario)?;
            if *declared_digest != &actual_digest {
                return Err(WireDocumentError::Invalid(format!(
                    "scenario `{}` digest does not match its canonical body",
                    scenario.metadata.execution.scenario_id
                )));
            }
            if scenario.authority.closed_bindings() != parts.subject.closed_bindings() {
                return Err(WireDocumentError::Invalid(format!(
                    "scenario `{}` source/catalog/fixture bindings differ from its subject",
                    scenario.metadata.execution.scenario_id
                )));
            }
            if previous
                .as_ref()
                .is_some_and(|identity: &WireExecutionIdentity| {
                    identity >= &scenario.metadata.execution
                })
            {
                return Err(WireDocumentError::Invalid(
                    "scenario records must be strictly ordered by execution identity".to_owned(),
                ));
            }
            previous = Some(scenario.metadata.execution.clone());
            scenario_digests.push(actual_digest);
        }
        parts
            .completion
            .validate()
            .map_err(WireDocumentError::Invalid)?;
        if parts.completion.scenario_digests != scenario_digests {
            return Err(WireDocumentError::Invalid(
                "completion does not bind the exact ordered scenario digests".to_owned(),
            ));
        }
        let scenario_bodies = parts
            .scenarios
            .iter()
            .map(|(_, body)| *body)
            .collect::<Vec<_>>();
        let actual_counts = WireOutcomeCounts::from_scenarios(&scenario_bodies)
            .map_err(WireDocumentError::Invalid)?;
        if parts.completion.counts != actual_counts {
            return Err(WireDocumentError::Invalid(
                "completion outcome counts differ from scenario records".to_owned(),
            ));
        }
        let payload_bytes = super::super::codec::encode_document(&self.records[..parts.run_index])?;
        let payload_digest = EvidenceDigest::from_bytes(&payload_bytes);
        parts
            .run
            .validate(&payload_digest)
            .map_err(WireDocumentError::Invalid)?;
        let run_bytes =
            super::super::codec::encode_document(&self.records[parts.run_index..=parts.run_index])?;
        if parts.binding.payload_digest != payload_digest
            || parts.binding.run_digest != parts.run.run_digest
            || parts.binding.binding_digest != binding_digest(&payload_bytes, &run_bytes)
        {
            return Err(WireDocumentError::Invalid(
                "outer binding does not cover the exact canonical payload and run".to_owned(),
            ));
        }
        Ok(())
    }

    fn parts(&self) -> Result<WireParts<'_>, WireDocumentError> {
        let [
            WireRecord::Schema { schema },
            WireRecord::Subject { subject },
            middle @ ..,
        ] = self.records.as_slice()
        else {
            return Err(WireDocumentError::Invalid(
                "document must begin with schema then subject records".to_owned(),
            ));
        };
        if schema != SCHEMA_ID {
            return Err(WireDocumentError::Invalid(format!(
                "unknown canonical evidence schema `{schema}`"
            )));
        }
        if middle.len() < 4 {
            return Err(WireDocumentError::Invalid(
                "document requires scenarios, completion, run, and binding".to_owned(),
            ));
        }
        let completion_offset = middle.len() - 3;
        let scenario_records = &middle[..completion_offset];
        if scenario_records.is_empty() {
            return Err(WireDocumentError::Invalid(
                "canonical evidence contains no scenarios".to_owned(),
            ));
        }
        let mut scenarios = Vec::with_capacity(scenario_records.len());
        for record in scenario_records {
            let WireRecord::Scenario {
                scenario_digest,
                scenario,
            } = record
            else {
                return Err(WireDocumentError::Invalid(
                    "non-scenario record appears before completion".to_owned(),
                ));
            };
            scenarios.push((scenario_digest, scenario.as_ref()));
        }
        let [
            WireRecord::Completion { completion },
            WireRecord::Run { run },
            WireRecord::Binding { binding },
        ] = &middle[completion_offset..]
        else {
            return Err(WireDocumentError::Invalid(
                "document must end with completion, run, then binding".to_owned(),
            ));
        };
        Ok(WireParts {
            subject,
            scenarios,
            completion,
            run,
            binding,
            run_index: self.records.len() - 2,
        })
    }
}

impl WireSubject {
    fn closed_bindings(&self) -> (&EvidenceDigest, &EvidenceDigest, &EvidenceDigest) {
        (
            &self.closed_catalog_digest,
            &self.feature_corpus_digest,
            &self.fixture_inventory_digest,
        )
    }
}

impl WireScenarioAuthority {
    fn closed_bindings(&self) -> (&EvidenceDigest, &EvidenceDigest, &EvidenceDigest) {
        (
            &self.catalog_digest,
            &self.feature_corpus_digest,
            &self.fixture_inventory_digest,
        )
    }
}

fn build_payload(
    report: &AutomatedEvidenceReport,
    subject: &AutomatedRunSubject,
) -> Result<Vec<WireRecord>, WireDocumentError> {
    let subject = WireSubject::from_runtime(report, subject).map_err(WireDocumentError::Invalid)?;
    let mut records = vec![
        WireRecord::Schema {
            schema: SCHEMA_ID.to_owned(),
        },
        WireRecord::Subject {
            subject: subject.clone(),
        },
    ];
    let mut scenario_digests = Vec::with_capacity(report.scenarios().len());
    for scenario in report.scenarios() {
        let body = WireScenarioBody::from_record(
            scenario,
            report.catalog_digest(),
            &subject.fixture_inventory_digest,
        )
        .map_err(WireDocumentError::Invalid)?;
        let digest = scenario_digest(&body)?;
        scenario_digests.push(digest.clone());
        records.push(WireRecord::Scenario {
            scenario_digest: digest,
            scenario: Box::new(body),
        });
    }
    records.push(WireRecord::Completion {
        completion: WireCompletion::from_report(report, scenario_digests)
            .map_err(WireDocumentError::Invalid)?,
    });
    Ok(records)
}

fn scenario_digest(body: &WireScenarioBody) -> Result<EvidenceDigest, WireDocumentError> {
    let bytes = serde_json::to_vec(body).map_err(WireDocumentError::Json)?;
    Ok(EvidenceDigest::from_bytes(&bytes))
}

fn binding_digest(payload: &[u8], run: &[u8]) -> EvidenceDigest {
    let mut bytes = Vec::new();
    for value in [
        b"acacia-acceptance-evidence-binding".as_slice(),
        payload,
        run,
    ] {
        bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
        bytes.extend_from_slice(value);
    }
    EvidenceDigest::from_bytes(&bytes)
}

fn target(value: ExecutionTarget) -> WireTarget {
    WireTarget::new(
        value.automation(),
        value.environment(),
        value.platform_target(),
    )
}
