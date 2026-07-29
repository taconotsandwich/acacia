mod fixture;

use std::{collections::BTreeSet, fmt::Write as _, str::FromStr as _};

use acacia_validation::{
    OracleClass, OracleIndependence, RequirementCriticality, RequirementId, ValidationOutcome,
};

use crate::{
    contract::{criticality_tag, independence_tag, parse_criticality, parse_independence},
    AcceptanceEnvironment, AutomationMode, ClockControl, ExecutionTarget, FixtureIdentity,
    GherkinScenarioId, PlatformTarget, RandomnessControl, ScenarioAdapter, ScenarioCapability,
    ScenarioCaseId, ScenarioExecutionId,
};
pub(super) use fixture::{decode_bytes, encode_bytes};
use fixture::{encode_fixture_files, parse_fixture_files, validate_fixture_identity};

const HEADER: &str = "acacia-acceptance-evidence\tschema=outline-case-orthogonal-target-execution-fixture-authority-mode-bytes-sha256";
pub const FINAL_MARKER: &str = "ACACIA_ACCEPTANCE_FINAL_V1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioEvidence {
    pub scenario_id: String,
    pub case_id: Option<ScenarioCaseId>,
    pub requirement_id: RequirementId,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub oracle_independence: OracleIndependence,
    pub automation: AutomationMode,
    pub clock: ClockControl,
    pub randomness: RandomnessControl,
    pub environment: AcceptanceEnvironment,
    pub platform_target: Option<PlatformTarget>,
    pub adapters: BTreeSet<ScenarioAdapter>,
    pub capabilities: BTreeSet<ScenarioCapability>,
    pub fixture: FixtureIdentity,
    pub outcome: ValidationOutcome,
    pub duration_ms: u128,
    pub reason: String,
}

impl ScenarioEvidence {
    pub fn execution_id(&self) -> Result<ScenarioExecutionId, String> {
        let scenario_id = GherkinScenarioId::parse(&self.scenario_id)
            .map_err(|error| format!("invalid scenario ID in evidence: {error}"))?;
        Ok(match &self.case_id {
            Some(case_id) => ScenarioExecutionId::outline(scenario_id, case_id.clone()),
            None => ScenarioExecutionId::ordinary(scenario_id),
        })
    }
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
    target: ExecutionTarget,
    scenarios: Vec<ScenarioEvidence>,
    summary: EvidenceSummary,
}

impl EvidenceReport {
    pub(crate) fn new(
        target: ExecutionTarget,
        mut scenarios: Vec<ScenarioEvidence>,
    ) -> Result<Self, String> {
        if scenarios.is_empty() {
            return Err(format!("{target} evidence report contains no scenarios"));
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
        for scenario in &scenarios {
            scenario.execution_id()?;
        }
        if let Some(scenario) = scenarios.iter().find(|scenario| {
            scenario.automation != target.automation()
                || scenario.environment != target.environment()
                || scenario.platform_target != target.platform_target()
        }) {
            return Err(format!(
                "scenario `{}` declares execution target `{}/{}/{}` outside report scope `{target}`",
                scenario.scenario_id,
                scenario.automation,
                scenario.environment,
                scenario.platform_target.map_or("-", PlatformTarget::as_str)
            ));
        }
        for scenario in &scenarios {
            if scenario.adapters.is_empty() {
                return Err(format!(
                    "scenario `{}` declares no execution adapter",
                    scenario.scenario_id
                ));
            }
            let binding_violations = crate::contract::platform_binding_violations(
                scenario.environment,
                scenario.platform_target,
                &scenario.adapters,
                &scenario.capabilities,
            );
            if !binding_violations.is_empty() {
                return Err(format!(
                    "scenario `{}` has invalid platform binding: {}",
                    scenario.scenario_id,
                    binding_violations.join("; ")
                ));
            }
            validate_fixture_identity(&scenario.scenario_id, &scenario.fixture)?;
        }
        scenarios.sort_by(|left, right| {
            (&left.scenario_id, &left.case_id).cmp(&(&right.scenario_id, &right.case_id))
        });
        for pair in scenarios.windows(2) {
            if pair[0].scenario_id == pair[1].scenario_id
                && pair[0].case_id.is_some() != pair[1].case_id.is_some()
            {
                return Err(format!(
                    "scenario `{}` mixes ordinary and Scenario Outline evidence identities",
                    pair[0].scenario_id
                ));
            }
            if pair[0].scenario_id == pair[1].scenario_id && pair[0].case_id == pair[1].case_id {
                return Err(format!(
                    "duplicate scenario evidence for `{}`",
                    execution_label(&pair[0])
                ));
            }
        }
        let summary = EvidenceSummary::from_scenarios(&scenarios);
        Ok(Self {
            target,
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
    pub const fn target(&self) -> ExecutionTarget {
        self.target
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
        writeln!(
            output,
            "scope\t{}\t{}\t{}",
            self.target.automation().as_str(),
            self.target.environment().as_str(),
            self.target
                .platform_target()
                .map_or("-", PlatformTarget::as_str)
        )
        .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        for scenario in &self.scenarios {
            writeln!(
                output,
                "scenario\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                encode_field(&scenario.scenario_id),
                scenario
                    .case_id
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |case_id| encode_field(case_id.as_str())),
                encode_field(scenario.requirement_id.as_str()),
                criticality_tag(scenario.criticality),
                scenario.oracle_class.as_str(),
                independence_tag(scenario.oracle_independence),
                scenario.automation.as_str(),
                scenario.clock.evidence_field(),
                scenario.randomness.evidence_field(),
                scenario.environment.as_str(),
                scenario
                    .platform_target
                    .map_or("-", PlatformTarget::as_str),
                encode_adapters(&scenario.adapters),
                encode_capabilities(&scenario.capabilities),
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
        let scope = scope
            .strip_prefix("scope\t")
            .ok_or_else(|| "expected execution scope immediately after evidence header".to_owned())?
            .split('\t')
            .collect::<Vec<_>>();
        let [automation, environment, platform_target] = scope.as_slice() else {
            return Err(
                "evidence execution scope must contain automation, environment, and platform target"
                    .to_owned(),
            );
        };
        let automation = AutomationMode::parse(automation)
            .ok_or_else(|| format!("invalid automation mode `{automation}` in evidence scope"))?;
        let environment = AcceptanceEnvironment::parse(environment)
            .ok_or_else(|| format!("invalid environment `{environment}` in evidence scope"))?;
        let target = match *platform_target {
            "-" if environment == AcceptanceEnvironment::Platform => {
                return Err(
                    "platform evidence scope must declare an exact platform target".to_owned(),
                );
            }
            "-" => ExecutionTarget::new(automation, environment),
            value => {
                if environment != AcceptanceEnvironment::Platform {
                    return Err(
                        "evidence scope declares a platform target outside the platform environment"
                            .to_owned(),
                    );
                }
                ExecutionTarget::for_platform(
                    automation,
                    PlatformTarget::parse(value).ok_or_else(|| {
                        format!("invalid platform target `{value}` in evidence scope")
                    })?,
                )
            }
        };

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
            if (&pair[0].scenario_id, &pair[0].case_id) >= (&pair[1].scenario_id, &pair[1].case_id)
            {
                return Err(format!(
                    "scenario evidence is duplicate or out of order at `{}`",
                    execution_label(&pair[1])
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
        let report = Self::new(target, scenarios)?;
        debug_assert_eq!(report.summary, actual);
        if report.encode() != source {
            return Err("evidence does not use its canonical byte encoding".to_owned());
        }
        Ok(report)
    }
}

fn parse_scenario(fields: &str) -> Result<ScenarioEvidence, String> {
    let fields = fields.split('\t').collect::<Vec<_>>();
    let [scenario_id, case_id, requirement_id, criticality, oracle, independence, automation, clock, randomness, environment, platform_target, adapters, capabilities, fixture_kind, fixture_name, fixture_source, fixture_digest, fixture_files, outcome, duration, reason] =
        fields.as_slice()
    else {
        return Err("scenario evidence must contain exactly twenty-one fields".to_owned());
    };

    let scenario_id = decode_field(scenario_id)?;
    GherkinScenarioId::parse(&scenario_id)
        .map_err(|error| format!("invalid scenario ID in evidence: {error}"))?;
    let case_id = match *case_id {
        "-" => None,
        value => Some(
            ScenarioCaseId::parse(decode_field(value)?)
                .map_err(|error| format!("invalid case ID in evidence: {error}"))?,
        ),
    };
    let requirement_id = RequirementId::parse(decode_field(requirement_id)?)
        .map_err(|error| format!("invalid requirement ID in evidence: {error}"))?;
    let criticality = parse_criticality(criticality)
        .ok_or_else(|| format!("invalid requirement criticality `{criticality}` in evidence"))?;
    let oracle_class = OracleClass::from_str(oracle)
        .map_err(|error| format!("invalid oracle class in evidence: {error}"))?;
    let oracle_independence = parse_independence(independence)
        .ok_or_else(|| format!("invalid oracle independence `{independence}` in evidence"))?;
    let automation = AutomationMode::parse(automation)
        .ok_or_else(|| format!("invalid automation mode `{automation}` in evidence"))?;
    let clock = ClockControl::parse_field(clock)
        .map_err(|error| format!("invalid clock control in evidence: {error}"))?;
    let randomness = RandomnessControl::parse_field(randomness)
        .map_err(|error| format!("invalid randomness control in evidence: {error}"))?;
    let environment = AcceptanceEnvironment::parse(environment)
        .ok_or_else(|| format!("invalid environment `{environment}` in evidence"))?;
    let platform_target = match *platform_target {
        "-" => None,
        value => Some(
            PlatformTarget::parse(value)
                .ok_or_else(|| format!("invalid platform target `{value}` in evidence"))?,
        ),
    };
    let adapters = parse_adapters(adapters)?;
    let capabilities = parse_capabilities(capabilities)?;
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
        case_id,
        requirement_id,
        criticality,
        oracle_class,
        oracle_independence,
        automation,
        clock,
        randomness,
        environment,
        platform_target,
        adapters,
        capabilities,
        fixture,
        outcome,
        duration_ms,
        reason,
    })
}

fn execution_label(scenario: &ScenarioEvidence) -> String {
    scenario.case_id.as_ref().map_or_else(
        || scenario.scenario_id.clone(),
        |case_id| format!("{}[{case_id}]", scenario.scenario_id),
    )
}

fn encode_adapters(adapters: &BTreeSet<ScenarioAdapter>) -> String {
    adapters
        .iter()
        .map(|adapter| adapter.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

fn encode_capabilities(capabilities: &BTreeSet<ScenarioCapability>) -> String {
    if capabilities.is_empty() {
        return "-".to_owned();
    }
    capabilities
        .iter()
        .map(|capability| capability.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_adapters(source: &str) -> Result<BTreeSet<ScenarioAdapter>, String> {
    if source.is_empty() || source == "-" {
        return Err("scenario adapter set must not be empty".to_owned());
    }
    parse_named_set(source, "adapter", ScenarioAdapter::parse)
}

fn parse_capabilities(source: &str) -> Result<BTreeSet<ScenarioCapability>, String> {
    if source == "-" {
        return Ok(BTreeSet::new());
    }
    if source.is_empty() {
        return Err("scenario capability set must use `-` when empty".to_owned());
    }
    parse_named_set(source, "capability", ScenarioCapability::parse)
}

fn parse_named_set<T: Copy + Ord>(
    source: &str,
    name: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<BTreeSet<T>, String> {
    let mut values = BTreeSet::new();
    for value in source.split(',') {
        let parsed =
            parse(value).ok_or_else(|| format!("unknown scenario {name} `{value}` in evidence"))?;
        if !values.insert(parsed) {
            return Err(format!("duplicate scenario {name} `{value}` in evidence"));
        }
    }
    Ok(values)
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
