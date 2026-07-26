use std::{fmt::Write as _, str::FromStr as _};

use acacia_validation::{
    OracleClass, OracleIndependence, RequirementCriticality, RequirementId, ValidationOutcome,
};

use crate::{
    contract::{
        criticality_tag, independence_tag, parse_criticality, parse_independence, valid_kebab_id,
    },
    AcceptanceEnvironment, ExecutionClass,
};

const HEADER: &str = "acacia-acceptance-evidence\t1";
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
    scenarios: Vec<ScenarioEvidence>,
    summary: EvidenceSummary,
}

impl EvidenceReport {
    pub(crate) fn new(mut scenarios: Vec<ScenarioEvidence>) -> Result<Self, String> {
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
        Ok(Self { scenarios, summary })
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
        for scenario in &self.scenarios {
            writeln!(
                output,
                "scenario\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                encode_field(&scenario.scenario_id),
                encode_field(scenario.requirement_id.as_str()),
                criticality_tag(scenario.criticality),
                scenario.oracle_class.as_str(),
                independence_tag(scenario.oracle_independence),
                scenario.environment.as_str(),
                scenario.execution_class.tag(),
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
        let declared = summary.ok_or_else(|| "missing evidence summary".to_owned())?;
        let actual = EvidenceSummary::from_scenarios(&scenarios);
        if declared != actual {
            return Err(format!(
                "evidence summary does not match scenario outcomes: \
                 declared {declared:?}, actual {actual:?}"
            ));
        }
        Ok(Self {
            scenarios,
            summary: actual,
        })
    }
}

fn parse_scenario(fields: &str) -> Result<ScenarioEvidence, String> {
    let fields = fields.split('\t').collect::<Vec<_>>();
    let [scenario_id, requirement_id, criticality, oracle, independence, environment, execution, outcome, duration, reason] =
        fields.as_slice()
    else {
        return Err("scenario evidence must contain exactly ten fields".to_owned());
    };

    let scenario_id = decode_field(scenario_id)?;
    if !valid_kebab_id(&scenario_id) {
        return Err(format!("invalid scenario ID `{scenario_id}` in evidence"));
    }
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
        outcome,
        duration_ms,
        reason,
    })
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

fn encode_field(value: &str) -> String {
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

fn decode_field(value: &str) -> Result<String, String> {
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
