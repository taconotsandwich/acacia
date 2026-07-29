use std::fmt::Write as _;

use acacia_validation::{
    EvidenceArtifact, EvidenceDigest, OracleClass, OracleIndependence, RunIdentity, RunProvenance,
};

use super::{
    format::{decode_bytes, decode_field, encode_bytes, encode_field},
    EvidenceReport,
};
use crate::{AutomationMode, GherkinScenarioId, ScenarioCaseId, ScenarioExecutionId};

const HEADER: &str = "acacia-acceptance-manual-evidence\t\
                      schema=independent-judgment-provenance-run-report-scenario-case-sha256";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualJudgmentArtifact {
    locator: String,
    media_type: String,
    content: Vec<u8>,
    content_digest: EvidenceDigest,
}

impl ManualJudgmentArtifact {
    #[must_use]
    pub fn locator(&self) -> &str {
        &self.locator
    }

    #[must_use]
    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }

    #[must_use]
    pub fn content_digest(&self) -> &EvidenceDigest {
        &self.content_digest
    }

    pub(crate) fn to_evidence_artifact(&self) -> Result<EvidenceArtifact, String> {
        EvidenceArtifact::new(
            self.locator.clone(),
            self.media_type.clone(),
            self.content.clone(),
        )
        .map_err(|error| format!("invalid manual judgment artifact: {error}"))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ManualScenarioBinding {
    execution_id: ScenarioExecutionId,
    fixture_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualEvidenceSubmission {
    report: EvidenceReport,
    report_digest: EvidenceDigest,
    repository_revision: String,
    reviewer_identity: String,
    procedure: String,
    judgment: ManualJudgmentArtifact,
    scenarios: Vec<ManualScenarioBinding>,
    run: RunIdentity,
    binding_digest: EvidenceDigest,
}

impl ManualEvidenceSubmission {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        report: EvidenceReport,
        repository_revision: impl Into<String>,
        reviewer_identity: impl Into<String>,
        procedure: impl Into<String>,
        artifact_locator: impl Into<String>,
        artifact_media_type: impl Into<String>,
        artifact_content: impl Into<Vec<u8>>,
        artifact_digest: EvidenceDigest,
        invocation_id: impl Into<String>,
        executor: impl Into<String>,
        environment: impl Into<String>,
        provenance: RunProvenance,
    ) -> Result<Self, String> {
        if report.target().automation() != AutomationMode::Manual {
            return Err("manual evidence requires a manual report scope".to_owned());
        }
        if report.scenarios().iter().any(|scenario| {
            scenario.oracle_class != OracleClass::HumanReview
                || scenario.oracle_independence != OracleIndependence::IndependentHumanJudgment
        }) {
            return Err(
                "manual evidence scenarios require independent human-judgment oracles".to_owned(),
            );
        }
        let repository_revision = repository_revision.into();
        let reviewer_identity = reviewer_identity.into();
        let procedure = procedure.into();
        let judgment = ManualJudgmentArtifact {
            locator: artifact_locator.into(),
            media_type: artifact_media_type.into(),
            content: artifact_content.into(),
            content_digest: artifact_digest,
        };
        require_nonblank(&repository_revision, "manual repository revision")?;
        require_nonblank(&reviewer_identity, "manual reviewer identity")?;
        require_nonblank(&procedure, "manual independent-judgment procedure")?;
        require_nonblank(&judgment.locator, "manual judgment artifact locator")?;
        require_nonblank(&judgment.media_type, "manual judgment artifact media type")?;
        if judgment.content.is_empty() {
            return Err("manual judgment artifact content must not be empty".to_owned());
        }
        if EvidenceDigest::from_bytes(&judgment.content) != judgment.content_digest {
            return Err("manual judgment artifact digest does not match its content".to_owned());
        }
        judgment.to_evidence_artifact()?;

        let report_bytes = report.encode().into_bytes();
        let report_digest = EvidenceDigest::from_bytes(&report_bytes);
        let scenarios = report
            .scenarios()
            .iter()
            .map(|scenario| {
                Ok(ManualScenarioBinding {
                    execution_id: scenario.execution_id()?,
                    fixture_digest: scenario.fixture.content_digest.clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let subject_digest = manual_subject_digest(
            &repository_revision,
            &reviewer_identity,
            &procedure,
            &judgment,
            &report_digest,
            &report_bytes,
            &scenarios,
        );
        let run = RunIdentity::new(
            invocation_id,
            subject_digest,
            executor,
            environment,
            provenance,
        )
        .map_err(|error| format!("invalid manual run identity: {error}"))?;
        let binding_digest = manual_binding_digest(
            &run,
            &repository_revision,
            &reviewer_identity,
            &procedure,
            &judgment,
            &report_digest,
            &report_bytes,
            &scenarios,
        );
        Ok(Self {
            report,
            report_digest,
            repository_revision,
            reviewer_identity,
            procedure,
            judgment,
            scenarios,
            run,
            binding_digest,
        })
    }

    #[must_use]
    pub fn report(&self) -> &EvidenceReport {
        &self.report
    }

    #[must_use]
    pub fn run(&self) -> &RunIdentity {
        &self.run
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        &self.repository_revision
    }

    #[must_use]
    pub fn reviewer_identity(&self) -> &str {
        &self.reviewer_identity
    }

    #[must_use]
    pub fn procedure(&self) -> &str {
        &self.procedure
    }

    #[must_use]
    pub fn judgment(&self) -> &ManualJudgmentArtifact {
        &self.judgment
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let report = self.report.encode();
        let mut output = String::from(HEADER);
        output.push('\n');
        writeln!(
            output,
            "reviewer\t{}",
            encode_field(&self.reviewer_identity)
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        writeln!(output, "procedure\t{}", encode_field(&self.procedure))
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        writeln!(
            output,
            "revision\t{}",
            encode_field(&self.repository_revision)
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        writeln!(
            output,
            "run\t{}\t{}\t{}\t{}\t{}\t{}",
            self.run.id(),
            encode_field(self.run.invocation_id()),
            self.run.subject_digest(),
            encode_field(self.run.executor()),
            encode_field(self.run.environment()),
            encode_field(&self.run.provenance().encode_json()),
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        writeln!(
            output,
            "judgment\t{}\t{}\t{}\t{}\t{}",
            encode_field(&self.judgment.locator),
            encode_field(&self.judgment.media_type),
            self.judgment.content_digest,
            self.judgment.content.len(),
            encode_bytes(&self.judgment.content),
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        writeln!(
            output,
            "report\t{}\t{}\t{}",
            self.report_digest,
            report.len(),
            encode_bytes(report.as_bytes()),
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        for scenario in &self.scenarios {
            writeln!(
                output,
                "scenario\t{}\t{}\t{}",
                encode_field(scenario.execution_id.scenario_id().as_str()),
                encode_field(
                    scenario
                        .execution_id
                        .case_id()
                        .map_or("-", ScenarioCaseId::as_str)
                ),
                scenario.fixture_digest,
            )
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        }
        writeln!(output, "binding\t{}", self.binding_digest)
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        output
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        if !source.ends_with('\n') {
            return Err("manual evidence must end with a newline".to_owned());
        }
        let mut lines = source.lines();
        if lines.next() != Some(HEADER) {
            return Err(format!("expected manual evidence header `{HEADER}`"));
        }
        let reviewer_identity = parse_single_field(&mut lines, "reviewer")?;
        let procedure = parse_single_field(&mut lines, "procedure")?;
        let repository_revision = parse_single_field(&mut lines, "revision")?;
        let run = parse_run(&mut lines)?;
        let judgment = parse_judgment(&mut lines)?;
        let (report, report_digest) = parse_report(&mut lines)?;
        let mut declared_scenarios = Vec::new();
        let declared_binding = loop {
            let line = lines
                .next()
                .ok_or_else(|| "missing manual evidence binding".to_owned())?;
            if let Some(binding) = line.strip_prefix("binding\t") {
                break EvidenceDigest::parse(binding)
                    .map_err(|error| format!("invalid manual binding digest: {error}"))?;
            }
            let fields = line
                .strip_prefix("scenario\t")
                .ok_or_else(|| format!("unknown manual evidence record `{line}`"))?
                .split('\t')
                .collect::<Vec<_>>();
            let [scenario_id, case_id, fixture_digest] = fields.as_slice() else {
                return Err("manual scenario binding must contain exactly three fields".to_owned());
            };
            let scenario_id = GherkinScenarioId::parse(decode_field(scenario_id)?)
                .map_err(|error| format!("invalid manual scenario ID: {error}"))?;
            let case_id = decode_field(case_id)?;
            let execution_id = if case_id == "-" {
                ScenarioExecutionId::ordinary(scenario_id)
            } else {
                ScenarioExecutionId::outline(
                    scenario_id,
                    ScenarioCaseId::parse(case_id)
                        .map_err(|error| format!("invalid manual case ID: {error}"))?,
                )
            };
            declared_scenarios.push(ManualScenarioBinding {
                execution_id,
                fixture_digest: EvidenceDigest::parse(*fixture_digest)
                    .map_err(|error| format!("invalid manual fixture digest: {error}"))?,
            });
        };
        if lines.next().is_some() {
            return Err("unexpected record after manual evidence binding".to_owned());
        }
        for pair in declared_scenarios.windows(2) {
            if pair[0].execution_id >= pair[1].execution_id {
                return Err("manual scenario bindings are duplicate or out of order".to_owned());
            }
        }

        let submission = Self::new(
            report,
            repository_revision,
            reviewer_identity,
            procedure,
            judgment.locator,
            judgment.media_type,
            judgment.content,
            judgment.content_digest,
            run.invocation_id().to_owned(),
            run.executor().to_owned(),
            run.environment().to_owned(),
            run.provenance().clone(),
        )?;
        if submission.report_digest != report_digest {
            return Err("manual report digest does not match its content".to_owned());
        }
        if submission.scenarios != declared_scenarios {
            return Err("manual scenario and fixture bindings do not match the report".to_owned());
        }
        if submission.run != run {
            return Err("manual run identity is not bound to the attestation".to_owned());
        }
        if submission.binding_digest != declared_binding {
            return Err("manual evidence binding digest does not match its fields".to_owned());
        }
        if submission.encode() != source {
            return Err("manual evidence does not use its canonical byte encoding".to_owned());
        }
        Ok(submission)
    }
}

fn parse_single_field<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    name: &str,
) -> Result<String, String> {
    lines
        .next()
        .and_then(|line| line.strip_prefix(&format!("{name}\t")))
        .ok_or_else(|| format!("missing manual {name} record"))
        .and_then(decode_field)
}

fn parse_run<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<RunIdentity, String> {
    let fields = lines
        .next()
        .and_then(|line| line.strip_prefix("run\t"))
        .ok_or_else(|| "missing manual run identity".to_owned())?
        .split('\t')
        .collect::<Vec<_>>();
    let [run_id, invocation_id, subject_digest, executor, environment, provenance] =
        fields.as_slice()
    else {
        return Err("manual run record must contain exactly six fields".to_owned());
    };
    let provenance = RunProvenance::parse_json(&decode_field(provenance)?)
        .map_err(|error| format!("invalid manual run provenance: {error}"))?;
    let run = RunIdentity::new(
        decode_field(invocation_id)?,
        EvidenceDigest::parse(*subject_digest)
            .map_err(|error| format!("invalid manual run subject digest: {error}"))?,
        decode_field(executor)?,
        decode_field(environment)?,
        provenance,
    )
    .map_err(|error| format!("invalid manual run identity: {error}"))?;
    let declared = EvidenceDigest::parse(*run_id)
        .map_err(|error| format!("invalid manual run digest: {error}"))?;
    if declared != *run.id() {
        return Err("manual run digest does not match its fields".to_owned());
    }
    Ok(run)
}

fn parse_judgment<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
) -> Result<ManualJudgmentArtifact, String> {
    let fields = lines
        .next()
        .and_then(|line| line.strip_prefix("judgment\t"))
        .ok_or_else(|| "missing manual judgment artifact".to_owned())?
        .split('\t')
        .collect::<Vec<_>>();
    let [locator, media_type, digest, length, content] = fields.as_slice() else {
        return Err("manual judgment record must contain exactly five fields".to_owned());
    };
    let content = decode_bytes(content)?;
    let declared_length = length
        .parse::<usize>()
        .map_err(|error| format!("invalid manual judgment length `{length}`: {error}"))?;
    if content.len() != declared_length {
        return Err(format!(
            "manual judgment declares {declared_length} bytes but records {}",
            content.len()
        ));
    }
    Ok(ManualJudgmentArtifact {
        locator: decode_field(locator)?,
        media_type: decode_field(media_type)?,
        content,
        content_digest: EvidenceDigest::parse(*digest)
            .map_err(|error| format!("invalid manual judgment digest: {error}"))?,
    })
}

fn parse_report<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
) -> Result<(EvidenceReport, EvidenceDigest), String> {
    let fields = lines
        .next()
        .and_then(|line| line.strip_prefix("report\t"))
        .ok_or_else(|| "missing manual report".to_owned())?
        .split('\t')
        .collect::<Vec<_>>();
    let [digest, length, content] = fields.as_slice() else {
        return Err("manual report record must contain exactly three fields".to_owned());
    };
    let content = decode_bytes(content)?;
    let declared_length = length
        .parse::<usize>()
        .map_err(|error| format!("invalid manual report length `{length}`: {error}"))?;
    if content.len() != declared_length {
        return Err(format!(
            "manual report declares {declared_length} bytes but records {}",
            content.len()
        ));
    }
    let digest = EvidenceDigest::parse(*digest)
        .map_err(|error| format!("invalid manual report digest: {error}"))?;
    if EvidenceDigest::from_bytes(&content) != digest {
        return Err("manual report digest does not match its content".to_owned());
    }
    let source = std::str::from_utf8(&content)
        .map_err(|error| format!("manual report is not UTF-8: {error}"))?;
    Ok((EvidenceReport::parse(source)?, digest))
}

#[allow(clippy::too_many_arguments)]
fn manual_subject_digest(
    revision: &str,
    reviewer: &str,
    procedure: &str,
    judgment: &ManualJudgmentArtifact,
    report_digest: &EvidenceDigest,
    report: &[u8],
    scenarios: &[ManualScenarioBinding],
) -> EvidenceDigest {
    digest_fields(
        b"acacia-manual-subject",
        revision,
        reviewer,
        procedure,
        judgment,
        report_digest,
        report,
        scenarios,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn manual_binding_digest(
    run: &RunIdentity,
    revision: &str,
    reviewer: &str,
    procedure: &str,
    judgment: &ManualJudgmentArtifact,
    report_digest: &EvidenceDigest,
    report: &[u8],
    scenarios: &[ManualScenarioBinding],
) -> EvidenceDigest {
    digest_fields(
        b"acacia-manual-binding",
        revision,
        reviewer,
        procedure,
        judgment,
        report_digest,
        report,
        scenarios,
        Some(run),
    )
}

#[allow(clippy::too_many_arguments)]
fn digest_fields(
    domain: &[u8],
    revision: &str,
    reviewer: &str,
    procedure: &str,
    judgment: &ManualJudgmentArtifact,
    report_digest: &EvidenceDigest,
    report: &[u8],
    scenarios: &[ManualScenarioBinding],
    run: Option<&RunIdentity>,
) -> EvidenceDigest {
    let mut encoded = Vec::new();
    append_field(&mut encoded, domain);
    for value in [
        revision.as_bytes(),
        reviewer.as_bytes(),
        procedure.as_bytes(),
        judgment.locator.as_bytes(),
        judgment.media_type.as_bytes(),
        judgment.content_digest.as_str().as_bytes(),
        &judgment.content,
        report_digest.as_str().as_bytes(),
        report,
    ] {
        append_field(&mut encoded, value);
    }
    for scenario in scenarios {
        append_field(
            &mut encoded,
            scenario.execution_id.scenario_id().as_str().as_bytes(),
        );
        append_field(
            &mut encoded,
            scenario
                .execution_id
                .case_id()
                .map_or(b"-".as_slice(), |case_id| case_id.as_str().as_bytes()),
        );
        append_field(&mut encoded, scenario.fixture_digest.as_str().as_bytes());
    }
    if let Some(run) = run {
        let provenance = run.provenance().encode_json();
        for value in [
            run.id().as_str().as_bytes(),
            run.invocation_id().as_bytes(),
            run.subject_digest().as_str().as_bytes(),
            run.executor().as_bytes(),
            run.environment().as_bytes(),
            provenance.as_bytes(),
        ] {
            append_field(&mut encoded, value);
        }
    }
    EvidenceDigest::from_bytes(&encoded)
}

fn append_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}

fn require_nonblank(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{field} must not be blank"))
    } else {
        Ok(())
    }
}
