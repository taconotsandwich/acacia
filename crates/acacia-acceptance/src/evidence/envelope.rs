use std::fmt::Write as _;

use acacia_validation::{EvidenceDigest, RunIdentity, RunProvenance};

use super::{
    format::{decode_bytes, decode_field, encode_bytes, encode_field},
    EvidenceReport,
};
use crate::{AcceptanceEnvironment, AutomationMode, ExecutionTarget, PlatformTarget};

const HEADER: &str =
    "acacia-acceptance-automated-evidence\tschema=trusted-target-components-revision-provenance-run-report-sha256";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutomatedRunSubject {
    target: ExecutionTarget,
    executable_digest: EvidenceDigest,
    feature_corpus_digest: EvidenceDigest,
    fixture_inventory_digest: EvidenceDigest,
    repository_revision: String,
}

impl AutomatedRunSubject {
    #[must_use]
    pub fn new(
        target: ExecutionTarget,
        executable_digest: EvidenceDigest,
        feature_corpus_digest: EvidenceDigest,
        fixture_inventory_digest: EvidenceDigest,
        repository_revision: impl Into<String>,
    ) -> Self {
        Self {
            target,
            executable_digest,
            feature_corpus_digest,
            fixture_inventory_digest,
            repository_revision: repository_revision.into(),
        }
    }

    #[must_use]
    pub const fn target(&self) -> ExecutionTarget {
        self.target
    }

    #[must_use]
    pub fn feature_corpus_digest(&self) -> &EvidenceDigest {
        &self.feature_corpus_digest
    }

    #[must_use]
    pub fn fixture_inventory_digest(&self) -> &EvidenceDigest {
        &self.fixture_inventory_digest
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        &self.repository_revision
    }

    #[must_use]
    pub fn digest(&self) -> EvidenceDigest {
        let mut encoded = Vec::new();
        for value in [
            b"acacia-automated-run-subject".as_slice(),
            self.target.automation().as_str().as_bytes(),
            self.target.environment().as_str().as_bytes(),
            self.target
                .platform_target()
                .map_or("-", PlatformTarget::as_str)
                .as_bytes(),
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutomatedEvidenceEnvelope {
    report: EvidenceReport,
    run: RunIdentity,
    subject: AutomatedRunSubject,
    report_digest: EvidenceDigest,
    binding_digest: EvidenceDigest,
}

impl AutomatedEvidenceEnvelope {
    pub fn new(
        report: EvidenceReport,
        run: RunIdentity,
        subject: AutomatedRunSubject,
    ) -> Result<Self, String> {
        if !report.target().is_automated() {
            return Err("manual evidence cannot use the automated evidence envelope".to_owned());
        }
        if report.target() != subject.target {
            return Err("automated report target does not match its run subject".to_owned());
        }
        if run.subject_digest() != &subject.digest() {
            return Err(
                "automated run subject digest does not match trusted component identities"
                    .to_owned(),
            );
        }
        if subject.repository_revision.trim().is_empty() {
            return Err("automated repository revision must not be blank".to_owned());
        }
        let report_bytes = report.encode().into_bytes();
        let report_digest = EvidenceDigest::from_bytes(&report_bytes);
        let binding_digest = binding_digest(&run, &subject, &report_digest, &report_bytes);
        Ok(Self {
            report,
            run,
            subject,
            report_digest,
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
    pub fn subject(&self) -> &AutomatedRunSubject {
        &self.subject
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        self.subject.repository_revision()
    }

    #[must_use]
    pub fn report_digest(&self) -> &EvidenceDigest {
        &self.report_digest
    }

    #[must_use]
    pub fn binding_digest(&self) -> &EvidenceDigest {
        &self.binding_digest
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let report = self.report.encode();
        let mut output = String::from(HEADER);
        output.push('\n');
        writeln!(
            output,
            "subject\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.subject.target.automation(),
            self.subject.target.environment(),
            self.subject
                .target
                .platform_target()
                .map_or("-", PlatformTarget::as_str),
            self.subject.executable_digest,
            self.subject.feature_corpus_digest,
            self.subject.fixture_inventory_digest,
            encode_field(&self.subject.repository_revision),
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        let provenance = self.run.provenance().encode_json();
        writeln!(
            output,
            "run\t{}\t{}\t{}\t{}\t{}\t{}",
            self.run.id(),
            encode_field(self.run.invocation_id()),
            self.run.subject_digest(),
            encode_field(self.run.executor()),
            encode_field(self.run.environment()),
            encode_field(&provenance),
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
        writeln!(output, "binding\t{}", self.binding_digest)
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        output
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        if !source.ends_with('\n') {
            return Err("automated evidence envelope must end with a newline".to_owned());
        }
        let mut lines = source.lines();
        if lines.next() != Some(HEADER) {
            return Err(format!("expected automated evidence header `{HEADER}`"));
        }
        let subject_fields = lines
            .next()
            .and_then(|line| line.strip_prefix("subject\t"))
            .ok_or_else(|| "missing automated run subject".to_owned())?
            .split('\t')
            .collect::<Vec<_>>();
        let [automation, environment, platform_target, executable_digest, feature_digest, fixture_digest, repository_revision] =
            subject_fields.as_slice()
        else {
            return Err("automated subject record must contain exactly seven fields".to_owned());
        };
        let automation = AutomationMode::parse(automation)
            .ok_or_else(|| format!("invalid automated subject automation `{automation}`"))?;
        let environment = AcceptanceEnvironment::parse(environment)
            .ok_or_else(|| format!("invalid automated subject environment `{environment}`"))?;
        let target = match *platform_target {
            "-" if environment == AcceptanceEnvironment::Platform => {
                return Err(
                    "automated platform subject must declare an exact platform target".to_owned(),
                );
            }
            "-" => ExecutionTarget::new(automation, environment),
            value => {
                if environment != AcceptanceEnvironment::Platform {
                    return Err(
                        "automated subject declares a platform target outside the platform \
                         environment"
                            .to_owned(),
                    );
                }
                ExecutionTarget::for_platform(
                    automation,
                    PlatformTarget::parse(value).ok_or_else(|| {
                        format!("invalid automated subject platform target `{value}`")
                    })?,
                )
            }
        };
        let subject = AutomatedRunSubject::new(
            target,
            EvidenceDigest::parse(*executable_digest)
                .map_err(|error| format!("invalid executable digest: {error}"))?,
            EvidenceDigest::parse(*feature_digest)
                .map_err(|error| format!("invalid feature corpus digest: {error}"))?,
            EvidenceDigest::parse(*fixture_digest)
                .map_err(|error| format!("invalid fixture inventory digest: {error}"))?,
            decode_field(repository_revision)?,
        );
        let run_fields = lines
            .next()
            .and_then(|line| line.strip_prefix("run\t"))
            .ok_or_else(|| "missing automated evidence run identity".to_owned())?;
        let run_fields = run_fields.split('\t').collect::<Vec<_>>();
        let [run_id, invocation_id, subject_digest, executor, environment, provenance] =
            run_fields.as_slice()
        else {
            return Err("automated evidence run record must contain exactly six fields".to_owned());
        };
        let provenance = RunProvenance::parse_json(&decode_field(provenance)?)
            .map_err(|error| format!("invalid automated run provenance: {error}"))?;
        let run = RunIdentity::new(
            decode_field(invocation_id)?,
            EvidenceDigest::parse(*subject_digest)
                .map_err(|error| format!("invalid automated run subject digest: {error}"))?,
            decode_field(executor)?,
            decode_field(environment)?,
            provenance,
        )
        .map_err(|error| format!("invalid automated run identity: {error}"))?;
        let declared_run_id = EvidenceDigest::parse(*run_id)
            .map_err(|error| format!("invalid automated run digest: {error}"))?;
        if declared_run_id != *run.id() {
            return Err("automated evidence run digest does not match its fields".to_owned());
        }

        let report_fields = lines
            .next()
            .and_then(|line| line.strip_prefix("report\t"))
            .ok_or_else(|| "missing automated evidence report".to_owned())?;
        let report_fields = report_fields.split('\t').collect::<Vec<_>>();
        let [report_digest, report_length, report_bytes] = report_fields.as_slice() else {
            return Err(
                "automated evidence report record must contain exactly three fields".to_owned(),
            );
        };
        let declared_report_digest = EvidenceDigest::parse(*report_digest)
            .map_err(|error| format!("invalid automated report digest: {error}"))?;
        let declared_report_length = report_length.parse::<usize>().map_err(|error| {
            format!("invalid automated report length `{report_length}`: {error}")
        })?;
        let report_bytes = decode_bytes(report_bytes)?;
        if report_bytes.len() != declared_report_length {
            return Err(format!(
                "automated report declares {declared_report_length} bytes but records {}",
                report_bytes.len()
            ));
        }
        if EvidenceDigest::from_bytes(&report_bytes) != declared_report_digest {
            return Err("automated report digest does not match its content".to_owned());
        }
        let report_source = std::str::from_utf8(&report_bytes)
            .map_err(|error| format!("automated report is not UTF-8: {error}"))?;
        let report = EvidenceReport::parse(report_source)?;

        let binding = lines
            .next()
            .and_then(|line| line.strip_prefix("binding\t"))
            .ok_or_else(|| "missing automated evidence binding digest".to_owned())?;
        let declared_binding = EvidenceDigest::parse(binding)
            .map_err(|error| format!("invalid automated binding digest: {error}"))?;
        if lines.next().is_some() {
            return Err("unexpected record after automated evidence binding".to_owned());
        }

        let envelope = Self::new(report, run, subject)?;
        if envelope.report_digest != declared_report_digest {
            return Err("automated report digest changed during validation".to_owned());
        }
        if envelope.binding_digest != declared_binding {
            return Err("automated evidence binding does not match its run and report".to_owned());
        }
        if envelope.encode() != source {
            return Err("automated evidence does not use its canonical byte encoding".to_owned());
        }
        Ok(envelope)
    }
}

fn binding_digest(
    run: &RunIdentity,
    subject: &AutomatedRunSubject,
    report_digest: &EvidenceDigest,
    report_bytes: &[u8],
) -> EvidenceDigest {
    let mut encoded = Vec::new();
    let provenance = run.provenance().encode_json();
    for value in [
        run.id().as_str().as_bytes(),
        run.invocation_id().as_bytes(),
        run.subject_digest().as_str().as_bytes(),
        run.executor().as_bytes(),
        run.environment().as_bytes(),
        provenance.as_bytes(),
        subject.target.automation().as_str().as_bytes(),
        subject.target.environment().as_str().as_bytes(),
        subject
            .target
            .platform_target()
            .map_or("-", PlatformTarget::as_str)
            .as_bytes(),
        subject.executable_digest.as_str().as_bytes(),
        subject.feature_corpus_digest.as_str().as_bytes(),
        subject.fixture_inventory_digest.as_str().as_bytes(),
        subject.repository_revision.as_bytes(),
        report_digest.as_str().as_bytes(),
        report_bytes,
    ] {
        encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
        encoded.extend_from_slice(value);
    }
    EvidenceDigest::from_bytes(&encoded)
}
