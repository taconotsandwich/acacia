use std::collections::BTreeSet;

use acacia_validation::{GherkinScenarioId, OracleClass, RequirementCriticality, RequirementId};

use super::{
    prefixed_values, ADAPTER_TAG, CAPABILITY_TAG, CLOCK_TAG, RANDOMNESS_TAG, SEED_TAG, TARGET_TAG,
    TIMESTEP_TAG,
};
use crate::contract::metadata::{
    parse_canonical_seed, parse_criticality, parse_independence, platform_binding_violations,
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget,
    RandomnessControl, ScenarioAdapter, ScenarioCapability,
};

pub(super) fn parse_scenario_id(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<GherkinScenarioId> {
    value.and_then(|value| match GherkinScenarioId::parse(value) {
        Ok(id) => Some(id),
        Err(error) => {
            violations.push(format!("{location}: {error}"));
            None
        }
    })
}

pub(super) fn parse_requirement_id(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<RequirementId> {
    value.and_then(|value| match RequirementId::parse(value) {
        Ok(id) => Some(id),
        Err(error) => {
            violations.push(format!(
                "{location}: malformed requirement ID `{value}`: {error}"
            ));
            None
        }
    })
}

pub(super) fn parse_criticality_value(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<RequirementCriticality> {
    value.and_then(|value| {
        let parsed = parse_criticality(value);
        if parsed.is_none() {
            violations.push(format!(
                "{location}: unknown requirement criticality `{value}`"
            ));
        }
        if parsed == Some(RequirementCriticality::Critical) {
            violations.push(format!(
                "{location}: `@criticality:critical` is unsupported because this Gherkin stack \
                 cannot author the required independent negative-control evidence"
            ));
        }
        parsed
    })
}

pub(super) fn parse_oracle(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<OracleClass> {
    value.and_then(|value| match value.parse::<OracleClass>() {
        Ok(class) => Some(class),
        Err(error) => {
            violations.push(format!("{location}: {error}"));
            None
        }
    })
}

pub(super) fn parse_independence_value(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<acacia_validation::OracleIndependence> {
    value.and_then(|value| {
        let parsed = parse_independence(value);
        if parsed.is_none() {
            violations.push(format!("{location}: unknown oracle independence `{value}`"));
        }
        parsed
    })
}

pub(super) fn parse_automation(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<AutomationMode> {
    value.and_then(|value| {
        let parsed = AutomationMode::parse(value);
        if parsed.is_none() {
            violations.push(format!(
                "{location}: unknown automation `{value}`; expected `automated` or `manual`"
            ));
        }
        parsed
    })
}

pub(super) fn parse_environment(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<AcceptanceEnvironment> {
    value.and_then(|value| {
        let parsed = AcceptanceEnvironment::parse(value);
        if parsed.is_none() {
            violations.push(format!(
                "{location}: unknown acceptance environment `{value}`"
            ));
        }
        parsed
    })
}

pub(super) fn parse_platform_target(
    tags: &[String],
    location: &str,
    violations: &mut Vec<String>,
) -> Option<PlatformTarget> {
    let values = prefixed_values(tags, TARGET_TAG);
    match values.as_slice() {
        [] => None,
        [value] => {
            let parsed = PlatformTarget::parse(value);
            if parsed.is_none() {
                violations.push(format!("{location}: unknown platform target `{value}`"));
            }
            parsed
        }
        _ => {
            violations.push(format!(
                "{location}: declare at most one `@target:<canonical-value>` tag"
            ));
            None
        }
    }
}

pub(super) fn validate_platform_target(
    environment: AcceptanceEnvironment,
    platform_target: Option<PlatformTarget>,
    adapters: &BTreeSet<ScenarioAdapter>,
    capabilities: &BTreeSet<ScenarioCapability>,
    location: &str,
    violations: &mut Vec<String>,
) {
    for violation in
        platform_binding_violations(environment, platform_target, adapters, capabilities)
    {
        violations.push(format!("{location}: {violation}"));
    }
}

pub(super) fn parse_clock(
    tags: &[String],
    location: &str,
    violations: &mut Vec<String>,
) -> Option<ClockControl> {
    let clocks = prefixed_values(tags, CLOCK_TAG);
    let timesteps = prefixed_values(tags, TIMESTEP_TAG);
    if clocks.len() + timesteps.len() != 1 {
        violations.push(format!(
            "{location}: declare exactly one clock control across `@clock:none`, \
             `@timestep:<positive-reduced-rational>`, or `@clock:wall`"
        ));
        return None;
    }
    if let [value] = clocks.as_slice() {
        return match *value {
            "none" => Some(ClockControl::None),
            "wall" => Some(ClockControl::Wall),
            _ => {
                violations.push(format!(
                    "{location}: unknown clock control `{value}`; expected `none` or `wall`"
                ));
                None
            }
        };
    }
    let value = timesteps[0];
    match FixedTimestep::parse(value) {
        Ok(timestep) => Some(ClockControl::Fixed(timestep)),
        Err(error) => {
            violations.push(format!(
                "{location}: malformed fixed timestep `{value}`: {error}"
            ));
            None
        }
    }
}

pub(super) fn parse_randomness(
    tags: &[String],
    location: &str,
    violations: &mut Vec<String>,
) -> Option<RandomnessControl> {
    let randomness = prefixed_values(tags, RANDOMNESS_TAG);
    let seeds = prefixed_values(tags, SEED_TAG);
    if randomness.len() + seeds.len() != 1 {
        violations.push(format!(
            "{location}: declare exactly one randomness control across `@randomness:none` or \
             `@seed:<u64>`"
        ));
        return None;
    }
    if let [value] = randomness.as_slice() {
        if *value == "none" {
            return Some(RandomnessControl::None);
        }
        violations.push(format!(
            "{location}: unknown randomness control `{value}`; expected `none`"
        ));
        return None;
    }
    let value = seeds[0];
    match parse_canonical_seed(value) {
        Ok(seed) => Some(RandomnessControl::Seed(seed)),
        Err(error) => {
            violations.push(format!("{location}: malformed seed `{value}`: {error}"));
            None
        }
    }
}

pub(super) fn parse_adapters(
    tags: &[String],
    location: &str,
    violations: &mut Vec<String>,
) -> Option<BTreeSet<ScenarioAdapter>> {
    let values = prefixed_values(tags, ADAPTER_TAG);
    if values.is_empty() {
        violations.push(format!(
            "{location}: missing adapter tag `@adapter:<canonical-value>`"
        ));
        return None;
    }
    parse_set(
        values,
        "adapter",
        ScenarioAdapter::parse,
        location,
        violations,
    )
}

pub(super) fn parse_capabilities(
    tags: &[String],
    location: &str,
    violations: &mut Vec<String>,
) -> Option<BTreeSet<ScenarioCapability>> {
    parse_set(
        prefixed_values(tags, CAPABILITY_TAG),
        "capability",
        ScenarioCapability::parse,
        location,
        violations,
    )
}

fn parse_set<T: Copy + Ord>(
    values: Vec<&str>,
    name: &str,
    parse: impl Fn(&str) -> Option<T>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<BTreeSet<T>> {
    let mut parsed = BTreeSet::new();
    let mut raw = BTreeSet::new();
    let mut valid = true;
    for value in values {
        if value.is_empty() {
            violations.push(format!("{location}: {name} tag has an empty value"));
            valid = false;
            continue;
        }
        if !raw.insert(value) {
            violations.push(format!(
                "{location}: duplicate {name} tag `@{name}:{value}`"
            ));
            valid = false;
            continue;
        }
        let Some(value) = parse(value) else {
            violations.push(format!("{location}: unknown {name} `{value}`"));
            valid = false;
            continue;
        };
        parsed.insert(value);
    }
    valid.then_some(parsed)
}
