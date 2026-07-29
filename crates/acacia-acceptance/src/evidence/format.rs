use std::{fmt::Write as _, path::Component, str::FromStr as _};

use acacia_validation::{
    OracleClass, OracleIndependence, RequirementCriticality, RequirementId, ValidationOutcome,
};

use crate::{
    contract::{criticality_tag, independence_tag, parse_criticality, parse_independence},
    fixture::fixture_content_digest,
    AcceptanceEnvironment, ExecutionClass, FixedTimestep, FixtureFileIdentity, FixtureIdentity,
    GherkinScenarioId, RandomnessControl, ScenarioDeterminism,
};

const HEADER: &str =
    "acacia-acceptance-evidence\tschema=class-determinism-fixture-authority-mode-bytes-sha256";
pub const FINAL_MARKER: &str = "ACACIA_ACCEPTANCE_FINAL_V1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioEvidence {
    pub scenario_id: String,
    pub requirement_id: RequirementId,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub oracle_independence: OracleIndependence,
    pub environment: AcceptanceEnvironment,
    pub execution_class: ExecutionClass,
    pub determinism: ScenarioDeterminism,
    pub fixture: FixtureIdentity,
    pub outcome: ValidationOutcome,
    pub duration_ms: u128,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EvidenceSummary {
    pub selected: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
}

impl EvidenceSummary {
    fn from_scenarios(scenarios: &[ScenarioEvidence]) -> Self {
        let mut summary = Self {
            selected: scenarios.len(),
            ..Self::default()
        };
        for scenario in scenarios {
            match scenario.outcome {
                ValidationOutcome::Passed => summary.passed += 1,
                ValidationOutcome::Failed => summary.failed += 1,
                ValidationOutcome::Skipped => summary.skipped += 1,
                _ => unreachable!("evidence reports validate scenario outcomes"),
            }
        }
        summary
    }

    #[must_use]
    pub fn marker(self) -> String {
        format!(
            "{FINAL_MARKER} selected={} passed={} failed={} skipped={}",
            self.selected, self.passed, self.failed, self.skipped
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceReport {
    execution_class: ExecutionClass,
    scenarios: Vec<ScenarioEvidence>,
    summary: EvidenceSummary,
}

impl EvidenceReport {
    pub(crate) fn new(
        execution_class: ExecutionClass,
        mut scenarios: Vec<ScenarioEvidence>,
    ) -> Result<Self, String> {
        if scenarios.is_empty() {
            return Err(format!(
                "{execution_class} evidence report contains no scenarios"
            ));
        }
        if let Some(scenario) = scenarios.iter().find(|scenario| {
            !matches!(
                scenario.outcome,
                ValidationOutcome::Passed | ValidationOutcome::Failed | ValidationOutcome::Skipped
            )
        }) {
            return Err(format!(
                "scenario `{}` has unsupported execution outcome `{}`",
                scenario.scenario_id,
                scenario.outcome.as_str()
            ));
        }
        if let Some(scenario) = scenarios
            .iter()
            .find(|scenario| scenario.execution_class != execution_class)
        {
            return Err(format!(
                "scenario `{}` declares execution class `{}` outside report scope `{execution_class}`",
                scenario.scenario_id, scenario.execution_class
            ));
        }
        for scenario in &scenarios {
            validate_fixture_identity(&scenario.scenario_id, &scenario.fixture)?;
        }
        scenarios.sort_by(|left, right| left.scenario_id.cmp(&right.scenario_id));
        for pair in scenarios.windows(2) {
            if pair[0].scenario_id == pair[1].scenario_id {
                return Err(format!(
                    "duplicate scenario evidence for `{}`",
                    pair[0].scenario_id
                ));
            }
        }
        let summary = EvidenceSummary::from_scenarios(&scenarios);
        Ok(Self {
            execution_class,
            scenarios,
            summary,
        })
    }

    #[must_use]
    pub fn is_success(&self) -> bool {
        self.summary.selected > 0 && self.summary.failed == 0 && self.summary.skipped == 0
    }

    #[must_use]
    pub fn scenarios(&self) -> &[ScenarioEvidence] {
        &self.scenarios
    }

    #[must_use]
    pub const fn execution_class(&self) -> ExecutionClass {
        self.execution_class
    }

    #[must_use]
    pub const fn summary(&self) -> EvidenceSummary {
        self.summary
    }

    #[must_use]
    pub fn marker(&self) -> String {
        self.summary.marker()
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let mut output = String::from(HEADER);
        output.push('\n');
        writeln!(output, "scope\t{}", self.execution_class.tag())
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        for scenario in &self.scenarios {
            writeln!(
                output,
                "scenario\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                encode_field(&scenario.scenario_id),
                encode_field(scenario.requirement_id.as_str()),
                criticality_tag(scenario.criticality),
                scenario.oracle_class.as_str(),
                independence_tag(scenario.oracle_independence),
                scenario.environment.as_str(),
                scenario.execution_class.tag(),
                scenario
                    .determinism
                    .randomness
                    .map_or_else(|| "-".to_owned(), RandomnessControl::evidence_field),
                scenario
                    .determinism
                    .fixed_timestep
                    .map_or_else(|| "-".to_owned(), |timestep| timestep.to_string()),
                scenario.fixture.source_kind.as_str(),
                encode_field(&scenario.fixture.name),
                encode_field(
                    scenario
                        .fixture
                        .source_path
                        .to_str()
                        .expect("validated fixture source paths are UTF-8"),
                ),
                scenario.fixture.content_digest.as_str(),
                encode_field(&encode_fixture_files(&scenario.fixture.files)),
                scenario.outcome.as_str(),
                scenario.duration_ms,
                encode_field(&scenario.reason),
            )
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        }
        writeln!(
            output,
            "summary\t{}\t{}\t{}\t{}",
            self.summary.selected, self.summary.passed, self.summary.failed, self.summary.skipped,
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        output
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        if !source.ends_with('\n') {
            return Err("evidence must end with a newline".to_owned());
        }
        let mut lines = source.lines();
        if lines.next() != Some(HEADER) {
            return Err(format!("expected evidence header `{HEADER}`"));
        }
        let scope = lines
            .next()
            .ok_or_else(|| "missing evidence execution scope".to_owned())?;
        let execution_class = scope
            .strip_prefix("scope\t")
            .ok_or_else(|| "expected execution scope immediately after evidence header".to_owned())?
            .parse::<ExecutionClass>()
            .map_err(|error| format!("invalid evidence execution scope: {error}"))?;

        let mut scenarios = Vec::new();
        let mut summary = None;
        for line in lines {
            if let Some(fields) = line.strip_prefix("scenario\t") {
                if summary.is_some() {
                    return Err("scenario evidence appears after the summary".to_owned());
                }
                scenarios.push(parse_scenario(fields)?);
            } else if let Some(fields) = line.strip_prefix("summary\t") {
                if summary.is_some() {
                    return Err("duplicate evidence summary".to_owned());
                }
                summary = Some(parse_summary(fields)?);
            } else if line.starts_with("scope\t") {
                return Err("duplicate evidence execution scope".to_owned());
            } else {
                return Err(format!("unknown evidence record `{line}`"));
            }
        }

        for pair in scenarios.windows(2) {
            if pair[0].scenario_id >= pair[1].scenario_id {
                return Err(format!(
                    "scenario evidence is duplicate or out of order at `{}`",
                    pair[1].scenario_id
                ));
            }
        }
        for scenario in &scenarios {
            validate_fixture_identity(&scenario.scenario_id, &scenario.fixture)?;
        }
        let declared = summary.ok_or_else(|| "missing evidence summary".to_owned())?;
        let actual = EvidenceSummary::from_scenarios(&scenarios);
        if declared != actual {
            return Err(format!(
                "evidence summary does not match scenario outcomes: \
                 declared {declared:?}, actual {actual:?}"
            ));
        }
        let report = Self::new(execution_class, scenarios)?;
        debug_assert_eq!(report.summary, actual);
        if report.encode() != source {
            return Err("evidence does not use its canonical byte encoding".to_owned());
        }
        Ok(report)
    }
}

fn parse_scenario(fields: &str) -> Result<ScenarioEvidence, String> {
    let fields = fields.split('\t').collect::<Vec<_>>();
    let [scenario_id, requirement_id, criticality, oracle, independence, environment, execution, randomness, timestep, fixture_kind, fixture_name, fixture_source, fixture_digest, fixture_files, outcome, duration, reason] =
        fields.as_slice()
    else {
        return Err("scenario evidence must contain exactly seventeen fields".to_owned());
    };

    let scenario_id = decode_field(scenario_id)?;
    GherkinScenarioId::parse(&scenario_id)
        .map_err(|error| format!("invalid scenario ID in evidence: {error}"))?;
    let requirement_id = RequirementId::parse(decode_field(requirement_id)?)
        .map_err(|error| format!("invalid requirement ID in evidence: {error}"))?;
    let criticality = parse_criticality(criticality)
        .ok_or_else(|| format!("invalid requirement criticality `{criticality}` in evidence"))?;
    let oracle_class = OracleClass::from_str(oracle)
        .map_err(|error| format!("invalid oracle class in evidence: {error}"))?;
    let oracle_independence = parse_independence(independence)
        .ok_or_else(|| format!("invalid oracle independence `{independence}` in evidence"))?;
    let environment = AcceptanceEnvironment::parse(environment)
        .ok_or_else(|| format!("invalid environment `{environment}` in evidence"))?;
    let execution_class = ExecutionClass::parse_tag(execution)
        .ok_or_else(|| format!("invalid execution class `{execution}` in evidence"))?;
    let randomness = RandomnessControl::parse_field(randomness)
        .map_err(|error| format!("invalid randomness control in evidence: {error}"))?;
    let fixed_timestep = match *timestep {
        "-" => None,
        value => Some(
            FixedTimestep::parse(value)
                .map_err(|error| format!("invalid fixed timestep in evidence: {error}"))?,
        ),
    };
    let determinism = ScenarioDeterminism {
        randomness,
        fixed_timestep,
    };
    let fixture = FixtureIdentity {
        name: decode_field(fixture_name)?,
        source_kind: crate::FixtureSourceKind::parse(fixture_kind)
            .ok_or_else(|| format!("invalid fixture source authority `{fixture_kind}`"))?,
        source_path: decode_field(fixture_source)?.into(),
        content_digest: acacia_validation::EvidenceDigest::parse(*fixture_digest)
            .map_err(|error| format!("invalid fixture digest in evidence: {error}"))?,
        files: parse_fixture_files(&decode_field(fixture_files)?)?,
    };
    let outcome = match *outcome {
        "passed" => ValidationOutcome::Passed,
        "failed" => ValidationOutcome::Failed,
        "skipped" => ValidationOutcome::Skipped,
        _ => return Err(format!("invalid scenario outcome `{outcome}`")),
    };
    let duration_ms = duration
        .parse::<u128>()
        .map_err(|error| format!("invalid scenario duration `{duration}`: {error}"))?;
    let reason = decode_field(reason)?;
    if reason.is_empty() {
        return Err("scenario evidence reason must not be empty".to_owned());
    }

    Ok(ScenarioEvidence {
        scenario_id,
        requirement_id,
        criticality,
        oracle_class,
        oracle_independence,
        environment,
        execution_class,
        determinism,
        fixture,
        outcome,
        duration_ms,
        reason,
    })
}

fn validate_fixture_identity(scenario_id: &str, fixture: &FixtureIdentity) -> Result<(), String> {
    if fixture.name.is_empty()
        || !fixture
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(format!(
            "scenario `{scenario_id}` has invalid fixture name `{}`",
            fixture.name
        ));
    }
    if !fixture.source_path.is_absolute() {
        return Err(format!(
            "scenario `{scenario_id}` fixture source {} is not canonical absolute provenance",
            fixture.source_path.display()
        ));
    }
    if fixture.source_path.to_str().is_none() {
        return Err(format!(
            "scenario `{scenario_id}` fixture source is not valid UTF-8"
        ));
    }
    if fixture
        .source_path
        .components()
        .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(format!(
            "scenario `{scenario_id}` fixture source {} is not lexically normalized",
            fixture.source_path.display()
        ));
    }
    if fixture.files.is_empty() {
        return Err(format!(
            "scenario `{scenario_id}` fixture inventory is empty"
        ));
    }
    for pair in fixture.files.windows(2) {
        if pair[0].relative_path >= pair[1].relative_path {
            return Err(format!(
                "scenario `{scenario_id}` fixture files are duplicate or out of order at `{}`",
                pair[1].relative_path
            ));
        }
    }
    for file in &fixture.files {
        if !valid_fixture_relative_path(&file.relative_path) {
            return Err(format!(
                "scenario `{scenario_id}` fixture inventory contains invalid relative path `{}`",
                file.relative_path
            ));
        }
        if file.byte_length != file.contents.len() as u64 {
            return Err(format!(
                "scenario `{scenario_id}` fixture file `{}` declares {} bytes but records {}",
                file.relative_path,
                file.byte_length,
                file.contents.len()
            ));
        }
        if file.permission_mode > 0o7777 {
            return Err(format!(
                "scenario `{scenario_id}` fixture file `{}` has invalid permission mode {}",
                file.relative_path, file.permission_mode
            ));
        }
        if file.content_digest != acacia_validation::EvidenceDigest::from_bytes(&file.contents) {
            return Err(format!(
                "scenario `{scenario_id}` fixture file `{}` digest does not match recorded bytes",
                file.relative_path
            ));
        }
    }
    if fixture.content_digest != fixture_content_digest(&fixture.files) {
        return Err(format!(
            "scenario `{scenario_id}` fixture tree digest does not match recorded files"
        ));
    }
    Ok(())
}

fn encode_fixture_files(files: &[FixtureFileIdentity]) -> String {
    files
        .iter()
        .map(|file| {
            format!(
                "{}|{}|{}|{}|{}",
                encode_field(&file.relative_path),
                file.permission_mode,
                file.byte_length,
                file.content_digest.as_str(),
                encode_bytes(&file.contents)
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_fixture_files(source: &str) -> Result<Vec<FixtureFileIdentity>, String> {
    if source.is_empty() {
        return Err("fixture file inventory must not be empty".to_owned());
    }
    source
        .split(',')
        .map(|record| {
            let fields = record.split('|').collect::<Vec<_>>();
            let [relative_path, permission_mode, byte_length, content_digest, contents] =
                fields.as_slice()
            else {
                return Err(format!("invalid fixture file identity `{record}`"));
            };
            Ok(FixtureFileIdentity {
                relative_path: decode_field(relative_path)?,
                permission_mode: permission_mode.parse::<u32>().map_err(|error| {
                    format!("invalid fixture file permission mode `{permission_mode}`: {error}")
                })?,
                byte_length: byte_length.parse::<u64>().map_err(|error| {
                    format!("invalid fixture file length `{byte_length}`: {error}")
                })?,
                content_digest: acacia_validation::EvidenceDigest::parse(*content_digest)
                    .map_err(|error| format!("invalid fixture file digest: {error}"))?,
                contents: decode_bytes(contents)?,
            })
        })
        .collect()
}

fn valid_fixture_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains('\\')
        && path
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
}

pub(super) fn encode_bytes(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02X}")
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
    }
    encoded
}

pub(super) fn decode_bytes(encoded: &str) -> Result<Vec<u8>, String> {
    if !encoded.len().is_multiple_of(2) {
        return Err("fixture file bytes contain a truncated hexadecimal byte".to_owned());
    }
    let bytes = encoded.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let digits = std::str::from_utf8(pair)
            .map_err(|error| format!("fixture file bytes are not ASCII: {error}"))?;
        decoded.push(
            u8::from_str_radix(digits, 16)
                .map_err(|error| format!("invalid fixture file byte `{digits}`: {error}"))?,
        );
    }
    if encode_bytes(&decoded) != encoded {
        return Err("fixture file bytes do not use canonical uppercase hexadecimal".to_owned());
    }
    Ok(decoded)
}

fn parse_summary(fields: &str) -> Result<EvidenceSummary, String> {
    let fields = fields.split('\t').collect::<Vec<_>>();
    let [selected, passed, failed, skipped] = fields.as_slice() else {
        return Err("evidence summary must contain exactly four counts".to_owned());
    };
    let parse = |name: &str, value: &str| {
        value
            .parse::<usize>()
            .map_err(|error| format!("invalid {name} count `{value}`: {error}"))
    };
    Ok(EvidenceSummary {
        selected: parse("selected", selected)?,
        passed: parse("passed", passed)?,
        failed: parse("failed", failed)?,
        skipped: parse("skipped", skipped)?,
    })
}

pub(super) fn encode_field(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}")
                .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        }
    }
    encoded
}

pub(super) fn decode_field(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let encoded = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| format!("truncated percent escape in `{value}`"))?;
            let digits = std::str::from_utf8(encoded)
                .map_err(|error| format!("invalid percent escape in `{value}`: {error}"))?;
            let byte = u8::from_str_radix(digits, 16)
                .map_err(|error| format!("invalid percent escape `%{digits}`: {error}"))?;
            decoded.push(byte);
            index += 3;
        } else if bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'-' | b'_' | b'.')
        {
            decoded.push(bytes[index]);
            index += 1;
        } else {
            return Err(format!(
                "unescaped byte {:?} in evidence field `{value}`",
                char::from(bytes[index])
            ));
        }
    }
    let decoded = String::from_utf8(decoded)
        .map_err(|error| format!("evidence field is not UTF-8: {error}"))?;
    if encode_field(&decoded) != value {
        return Err(format!(
            "evidence field `{value}` does not use canonical percent encoding"
        ));
    }
    Ok(decoded)
}
