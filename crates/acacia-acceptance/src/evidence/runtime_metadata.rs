use std::collections::BTreeSet;

use crate::{ScenarioAdapter, ScenarioCapability, ScenarioMetadata};

pub(super) fn validate_runtime_tags(
    tags: &[String],
    scenario_id: &str,
    metadata: &ScenarioMetadata,
) -> Result<(), String> {
    validate_singleton(
        tags,
        scenario_id,
        "requirement",
        "requirement:",
        metadata.requirement_id.as_str(),
    )?;
    validate_singleton(
        tags,
        scenario_id,
        "criticality",
        "criticality:",
        crate::contract::criticality_tag(metadata.criticality),
    )?;
    validate_singleton(
        tags,
        scenario_id,
        "oracle",
        "oracle:",
        metadata.oracle_class.as_str(),
    )?;
    validate_singleton(
        tags,
        scenario_id,
        "oracle independence",
        "independence:",
        crate::contract::independence_tag(metadata.oracle_independence),
    )?;
    validate_singleton(
        tags,
        scenario_id,
        "automation",
        "automation:",
        metadata.automation.as_str(),
    )?;
    validate_singleton(
        tags,
        scenario_id,
        "environment",
        "environment:",
        metadata.environment.as_str(),
    )?;
    let target_values = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix("target:"))
        .collect::<Vec<_>>();
    match metadata.platform_target {
        Some(expected) if target_values.as_slice() == [expected.as_str()] => {}
        None if target_values.is_empty() => {}
        _ => {
            return Err(format!(
                "runtime platform target metadata for `{scenario_id}` does not exactly match \
                 validated metadata"
            ));
        }
    }

    let clock_tags = tags
        .iter()
        .filter(|tag| tag.starts_with("clock:") || tag.starts_with("timestep:"))
        .collect::<Vec<_>>();
    let expected_clock_tag = metadata.clock.tag();
    if clock_tags.as_slice() != [&expected_clock_tag] {
        return Err(format!(
            "runtime clock metadata for `{scenario_id}` does not exactly match validated tag `@{}`",
            metadata.clock.tag()
        ));
    }
    let randomness_tags = tags
        .iter()
        .filter(|tag| tag.starts_with("randomness:") || tag.starts_with("seed:"))
        .collect::<Vec<_>>();
    let expected_randomness_tag = metadata.randomness.tag();
    if randomness_tags.as_slice() != [&expected_randomness_tag] {
        return Err(format!(
            "runtime randomness metadata for `{scenario_id}` does not exactly match validated tag `@{}`",
            metadata.randomness.tag()
        ));
    }
    validate_set(
        tags,
        scenario_id,
        "adapter",
        "adapter:",
        &metadata.adapters,
        ScenarioAdapter::parse,
    )?;
    validate_set(
        tags,
        scenario_id,
        "capability",
        "capability:",
        &metadata.capabilities,
        ScenarioCapability::parse,
    )?;
    if tags.iter().any(|tag| {
        matches!(
            tag.as_str(),
            "deterministic" | "gpu" | "wallclock" | "manual"
        )
    }) {
        return Err(format!(
            "runtime metadata for `{scenario_id}` contains a forbidden legacy execution tag"
        ));
    }
    Ok(())
}

fn validate_set<T: Copy + Ord>(
    tags: &[String],
    scenario_id: &str,
    name: &str,
    prefix: &str,
    expected: &BTreeSet<T>,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<(), String> {
    let mut actual = BTreeSet::new();
    for value in tags.iter().filter_map(|tag| tag.strip_prefix(prefix)) {
        let parsed = parse(value).ok_or_else(|| {
            format!("runtime {name} metadata for `{scenario_id}` contains unknown value `{value}`")
        })?;
        if !actual.insert(parsed) {
            return Err(format!(
                "runtime {name} metadata for `{scenario_id}` contains duplicate value `{value}`"
            ));
        }
    }
    if &actual != expected {
        return Err(format!(
            "runtime {name} metadata for `{scenario_id}` does not exactly match validated values"
        ));
    }
    Ok(())
}

fn validate_singleton(
    tags: &[String],
    scenario_id: &str,
    name: &str,
    prefix: &str,
    expected: &str,
) -> Result<(), String> {
    let values = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix(prefix))
        .collect::<Vec<_>>();
    if values.as_slice() != [expected] {
        return Err(format!(
            "runtime {name} metadata for `{scenario_id}` does not exactly match validated tag \
             `@{prefix}{expected}`"
        ));
    }
    Ok(())
}
