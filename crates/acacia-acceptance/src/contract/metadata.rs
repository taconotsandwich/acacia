use std::{fmt, path::PathBuf};

use acacia_validation::{
    GherkinScenarioId, OracleClass, OracleIndependence, RequirementCriticality, RequirementId,
};

use super::execution::ExecutionClass;

/// Primary execution environment required by a scenario.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AcceptanceEnvironment {
    Headless,
    Editor,
    Gpu,
    Managed,
    Network,
    Platform,
}

impl AcceptanceEnvironment {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "headless" => Some(Self::Headless),
            "editor" => Some(Self::Editor),
            "gpu" => Some(Self::Gpu),
            "managed" => Some(Self::Managed),
            "network" => Some(Self::Network),
            "platform" => Some(Self::Platform),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::Editor => "editor",
            Self::Gpu => "gpu",
            Self::Managed => "managed",
            Self::Network => "network",
            Self::Platform => "platform",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RandomnessControl {
    None,
    Seed(u64),
}

impl RandomnessControl {
    pub(crate) fn parse_field(value: &str) -> Result<Option<Self>, String> {
        match value {
            "-" => Ok(None),
            "none" => Ok(Some(Self::None)),
            _ => value
                .strip_prefix("seed:")
                .ok_or_else(|| format!("expected `-`, `none`, or `seed:<u64>`, found `{value}`"))
                .and_then(parse_canonical_seed)
                .map(|seed| Some(Self::Seed(seed))),
        }
    }

    #[must_use]
    pub fn tag(self) -> String {
        match self {
            Self::None => "randomness:none".to_owned(),
            Self::Seed(seed) => format!("seed:{seed}"),
        }
    }

    #[must_use]
    pub fn evidence_field(self) -> String {
        match self {
            Self::None => "none".to_owned(),
            Self::Seed(seed) => format!("seed:{seed}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FixedTimestep {
    numerator: u64,
    denominator: u64,
}

impl FixedTimestep {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        let Some((numerator, denominator)) = value.split_once('/') else {
            return Err("expected a positive reduced rational such as `1/60`".to_owned());
        };
        if denominator.contains('/') {
            return Err("expected exactly one `/` separator".to_owned());
        }
        let numerator_value = parse_canonical_u64(numerator, "timestep numerator")?;
        let denominator_value = parse_canonical_u64(denominator, "timestep denominator")?;
        if numerator_value == 0 || denominator_value == 0 {
            return Err("timestep numerator and denominator must both be nonzero".to_owned());
        }
        if greatest_common_divisor(numerator_value, denominator_value) != 1 {
            return Err("timestep rational must be reduced to canonical form".to_owned());
        }
        Ok(Self {
            numerator: numerator_value,
            denominator: denominator_value,
        })
    }

    #[must_use]
    pub const fn numerator(self) -> u64 {
        self.numerator
    }

    #[must_use]
    pub const fn denominator(self) -> u64 {
        self.denominator
    }
}

impl fmt::Display for FixedTimestep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.numerator, self.denominator)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct ScenarioDeterminism {
    pub randomness: Option<RandomnessControl>,
    pub fixed_timestep: Option<FixedTimestep>,
}

impl ScenarioDeterminism {
    #[must_use]
    pub fn tags(self) -> Vec<String> {
        let mut tags = Vec::with_capacity(2);
        if let Some(randomness) = self.randomness {
            tags.push(randomness.tag());
        }
        if let Some(timestep) = self.fixed_timestep {
            tags.push(format!("timestep:{timestep}"));
        }
        tags
    }
}

/// Validated identity and qualification fields for one logical scenario.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioMetadata {
    pub source_path: PathBuf,
    pub source_line: usize,
    pub feature: String,
    pub scenario: String,
    pub scenario_id: GherkinScenarioId,
    pub requirement_id: RequirementId,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub oracle_independence: OracleIndependence,
    pub environment: AcceptanceEnvironment,
    pub execution_class: ExecutionClass,
    pub determinism: ScenarioDeterminism,
}

pub(crate) fn parse_canonical_seed(value: &str) -> Result<u64, String> {
    parse_canonical_u64(value, "seed")
}

fn parse_canonical_u64(value: &str, name: &str) -> Result<u64, String> {
    if value.is_empty() {
        return Err(format!("{name} must not be empty"));
    }
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("{name} must contain only ASCII decimal digits"));
    }
    let parsed = value
        .parse::<u64>()
        .map_err(|error| format!("{name} is outside the u64 range: {error}"))?;
    if parsed.to_string() != value {
        return Err(format!("{name} must use canonical decimal encoding"));
    }
    Ok(parsed)
}

const fn greatest_common_divisor(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

pub(crate) fn parse_criticality(value: &str) -> Option<RequirementCriticality> {
    match value {
        "advisory" => Some(RequirementCriticality::Advisory),
        "required" => Some(RequirementCriticality::Required),
        "critical" => Some(RequirementCriticality::Critical),
        _ => None,
    }
}

pub(crate) const fn criticality_tag(value: RequirementCriticality) -> &'static str {
    match value {
        RequirementCriticality::Advisory => "advisory",
        RequirementCriticality::Required => "required",
        RequirementCriticality::Critical => "critical",
    }
}

pub(crate) fn parse_independence(value: &str) -> Option<OracleIndependence> {
    match value {
        "implementation-coupled" => Some(OracleIndependence::ImplementationCoupled),
        "independently-derived" => Some(OracleIndependence::IndependentlyDerived),
        "external-authority" => Some(OracleIndependence::ExternalAuthority),
        "independent-human-judgment" => Some(OracleIndependence::IndependentHumanJudgment),
        _ => None,
    }
}

pub(crate) const fn independence_tag(value: OracleIndependence) -> &'static str {
    match value {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    }
}
