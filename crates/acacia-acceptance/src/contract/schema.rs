mod metadata_values;

use std::collections::HashMap;

use acacia_validation::GherkinScenarioId;
use cucumber::gherkin::{Feature, Scenario};

use super::{
    execution::{validate_allow_skipped, validate_automation_oracle, validate_retry_tags},
    steps::validate_scenario_step_phases,
    FeatureContractError, ScenarioMetadata,
};
use metadata_values::*;

const SCENARIO_TAG: &str = "scenario:";
const REQUIREMENT_TAG: &str = "requirement:";
const CRITICALITY_TAG: &str = "criticality:";
const ORACLE_TAG: &str = "oracle:";
const INDEPENDENCE_TAG: &str = "independence:";
const AUTOMATION_TAG: &str = "automation:";
const CLOCK_TAG: &str = "clock:";
const TIMESTEP_TAG: &str = "timestep:";
const RANDOMNESS_TAG: &str = "randomness:";
const SEED_TAG: &str = "seed:";
const ENVIRONMENT_TAG: &str = "environment:";
const TARGET_TAG: &str = "target:";
const ADAPTER_TAG: &str = "adapter:";
const CAPABILITY_TAG: &str = "capability:";
pub(crate) const LEGACY_EXECUTION_TAGS: [&str; 4] = ["deterministic", "gpu", "wallclock", "manual"];
const METADATA_TAGS: [(&str, &str); 14] = [
    ("scenario ID", SCENARIO_TAG),
    ("requirement ID", REQUIREMENT_TAG),
    ("requirement criticality", CRITICALITY_TAG),
    ("oracle class", ORACLE_TAG),
    ("oracle independence", INDEPENDENCE_TAG),
    ("automation", AUTOMATION_TAG),
    ("clock control", CLOCK_TAG),
    ("fixed timestep", TIMESTEP_TAG),
    ("randomness control", RANDOMNESS_TAG),
    ("seed", SEED_TAG),
    ("environment", ENVIRONMENT_TAG),
    ("platform target", TARGET_TAG),
    ("adapter", ADAPTER_TAG),
    ("capability", CAPABILITY_TAG),
];

pub(super) fn validate_feature_schema(
    features: &[Feature],
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    let mut violations = Vec::new();
    let mut metadata = Vec::new();
    let mut scenario_ids = HashMap::<GherkinScenarioId, String>::new();
    let mut scenario_count = 0usize;

    for feature in features {
        validate_non_scenario_tags(feature, "feature", &feature.tags, &mut violations);
        for scenario in &feature.scenarios {
            scenario_count += 1;
            validate_scenario(
                feature,
                scenario,
                &mut scenario_ids,
                &mut metadata,
                &mut violations,
            );
        }
        for rule in &feature.rules {
            validate_non_scenario_tags(feature, "rule", &rule.tags, &mut violations);
            for scenario in &rule.scenarios {
                scenario_count += 1;
                validate_scenario(
                    feature,
                    scenario,
                    &mut scenario_ids,
                    &mut metadata,
                    &mut violations,
                );
            }
        }
    }

    if scenario_count == 0 {
        violations.push("feature suite contains no scenarios".to_owned());
    }
    if violations.is_empty() {
        Ok(metadata)
    } else {
        Err(FeatureContractError::new(violations))
    }
}

fn validate_scenario(
    feature: &Feature,
    scenario: &Scenario,
    scenario_ids: &mut HashMap<GherkinScenarioId, String>,
    metadata: &mut Vec<ScenarioMetadata>,
    violations: &mut Vec<String>,
) {
    let location = scenario_location(feature, scenario);
    let source_path = feature.path.clone().or_else(|| {
        violations.push(format!(
            "{location}: scenario source path is unavailable; load features from files"
        ));
        None
    });
    let source_line = if scenario.position.line == 0 {
        violations.push(format!("{location}: scenario source line is unavailable"));
        None
    } else {
        Some(scenario.position.line)
    };
    validate_allow_skipped(&location, &scenario.tags, violations);
    validate_retry_tags(&location, &scenario.tags, violations);
    validate_legacy_tags(&scenario.tags, &location, violations);
    validate_outline(feature, scenario, &location, violations);
    validate_scenario_step_phases(scenario, &location, violations);

    let scenario_id = parse_scenario_id(
        metadata_value(
            &scenario.tags,
            "scenario ID",
            SCENARIO_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let requirement_id = parse_requirement_id(
        metadata_value(
            &scenario.tags,
            "requirement ID",
            REQUIREMENT_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let criticality = parse_criticality_value(
        metadata_value(
            &scenario.tags,
            "requirement criticality",
            CRITICALITY_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let oracle_class = parse_oracle(
        metadata_value(
            &scenario.tags,
            "oracle class",
            ORACLE_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let oracle_independence = parse_independence_value(
        metadata_value(
            &scenario.tags,
            "oracle independence",
            INDEPENDENCE_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let automation = parse_automation(
        metadata_value(
            &scenario.tags,
            "automation",
            AUTOMATION_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let environment = parse_environment(
        metadata_value(
            &scenario.tags,
            "environment",
            ENVIRONMENT_TAG,
            &location,
            violations,
        ),
        &location,
        violations,
    );
    let clock = parse_clock(&scenario.tags, &location, violations);
    let randomness = parse_randomness(&scenario.tags, &location, violations);
    let platform_target = parse_platform_target(&scenario.tags, &location, violations);
    let adapters = parse_adapters(&scenario.tags, &location, violations);
    let capabilities = parse_capabilities(&scenario.tags, &location, violations);

    if let (Some(automation), Some(oracle_class), Some(oracle_independence)) =
        (automation, oracle_class, oracle_independence)
    {
        validate_automation_oracle(
            automation,
            oracle_class,
            oracle_independence,
            &location,
            violations,
        );
    }
    if let (Some(environment), Some(adapters), Some(capabilities)) =
        (environment, adapters.as_ref(), capabilities.as_ref())
    {
        validate_platform_target(
            environment,
            platform_target,
            adapters,
            capabilities,
            &location,
            violations,
        );
    }
    if let Some(id) = scenario_id.as_ref() {
        if let Some(first_location) = scenario_ids.get(id) {
            violations.push(format!(
                "{location}: duplicate scenario ID `{id}` first declared at {first_location}"
            ));
        } else {
            scenario_ids.insert(id.clone(), location.clone());
        }
    }

    if let (
        Some(scenario_id),
        Some(requirement_id),
        Some(criticality),
        Some(oracle_class),
        Some(oracle_independence),
        Some(automation),
        Some(clock),
        Some(randomness),
        Some(environment),
        Some(adapters),
        Some(capabilities),
        Some(source_path),
        Some(source_line),
    ) = (
        scenario_id,
        requirement_id,
        criticality,
        oracle_class,
        oracle_independence,
        automation,
        clock,
        randomness,
        environment,
        adapters,
        capabilities,
        source_path,
        source_line,
    ) {
        metadata.push(ScenarioMetadata {
            source_path,
            source_line,
            feature: feature.name.clone(),
            scenario: scenario.name.clone(),
            scenario_id,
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
        });
    }
}

fn validate_outline(
    feature: &Feature,
    scenario: &Scenario,
    location: &str,
    violations: &mut Vec<String>,
) {
    let is_outline = scenario.keyword.trim() != "Scenario" || !scenario.examples.is_empty();
    if !is_outline {
        return;
    }
    let mut case_ids = HashMap::<String, usize>::new();
    if scenario.examples.is_empty() {
        violations.push(format!(
            "{location}: Scenario Outline requires at least one Examples table"
        ));
    }
    for examples in &scenario.examples {
        validate_non_scenario_tags(feature, "examples", &examples.tags, violations);
        let examples_location = format!(
            "{}:{}: examples",
            feature_path(feature),
            examples.position.line
        );
        let Some(table) = examples.table.as_ref() else {
            violations.push(format!(
                "{examples_location}: Examples requires a header and at least one data row"
            ));
            continue;
        };
        let Some((header, rows)) = table.rows.split_first() else {
            violations.push(format!(
                "{examples_location}: Examples requires a header and at least one data row"
            ));
            continue;
        };
        let case_columns = header
            .iter()
            .enumerate()
            .filter_map(|(index, name)| (name == "case_id").then_some(index))
            .collect::<Vec<_>>();
        let [case_column] = case_columns.as_slice() else {
            violations.push(format!(
                "{examples_location}: Examples must contain exactly one `case_id` column"
            ));
            continue;
        };
        if rows.is_empty() {
            violations.push(format!(
                "{examples_location}: Examples requires at least one data row"
            ));
        }
        for (row_index, row) in rows.iter().enumerate() {
            let line = examples.position.line + row_index + 2;
            if row.len() != header.len() {
                violations.push(format!(
                    "{}:{line}: Examples row has {} cells but its header has {}",
                    feature_path(feature),
                    row.len(),
                    header.len()
                ));
                continue;
            }
            let case_id = &row[*case_column];
            if !valid_case_id(case_id) {
                violations.push(format!(
                    "{}:{line}: malformed Scenario Outline case_id `{case_id}`; expected nonempty \
                     lowercase kebab-case",
                    feature_path(feature)
                ));
                continue;
            }
            if let Some(first_line) = case_ids.insert(case_id.clone(), line) {
                violations.push(format!(
                    "{}:{line}: duplicate Scenario Outline case_id `{case_id}` first declared at \
                     line {first_line}",
                    feature_path(feature)
                ));
            }
        }
    }
    violations.push(format!(
        "{location}: Scenario Outlines are execution-unsupported until fixture, partition, and \
         evidence records bind every validated `case_id`"
    ));
}

fn valid_case_id(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn metadata_value<'tags>(
    tags: &'tags [String],
    name: &str,
    prefix: &str,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<&'tags str> {
    let values = prefixed_values(tags, prefix);
    match values.as_slice() {
        [] => {
            violations.push(format!("{location}: missing {name} tag `@{prefix}<value>`"));
            None
        }
        [""] => {
            violations.push(format!("{location}: {name} tag has an empty value"));
            None
        }
        [value] => Some(*value),
        _ => {
            violations.push(format!(
                "{location}: duplicate {name} tags; exactly one is required"
            ));
            None
        }
    }
}

fn prefixed_values<'tags>(tags: &'tags [String], prefix: &str) -> Vec<&'tags str> {
    tags.iter()
        .filter_map(|tag| tag.strip_prefix(prefix))
        .collect()
}

fn validate_legacy_tags(tags: &[String], location: &str, violations: &mut Vec<String>) {
    for tag in tags {
        if LEGACY_EXECUTION_TAGS.contains(&tag.as_str()) {
            violations.push(format!(
                "{location}: legacy execution tag `@{tag}` is forbidden; declare orthogonal \
                 automation, clock, randomness, environment, adapter, and capability metadata"
            ));
        }
    }
}

fn validate_non_scenario_tags(
    feature: &Feature,
    scope: &str,
    tags: &[String],
    violations: &mut Vec<String>,
) {
    let location = super::feature_location(feature);
    validate_allow_skipped(&format!("{location}: {scope}"), tags, violations);
    validate_retry_tags(&format!("{location}: {scope}"), tags, violations);
    validate_legacy_tags(tags, &format!("{location}: {scope}"), violations);
    for (name, prefix) in METADATA_TAGS {
        if tags.iter().any(|tag| tag.starts_with(prefix)) {
            violations.push(format!(
                "{location}: {name} metadata must be declared on each scenario, not on a {scope}"
            ));
        }
    }
}

fn scenario_location(feature: &Feature, scenario: &Scenario) -> String {
    format!(
        "{}:{}: scenario `{}`",
        feature_path(feature),
        scenario.position.line,
        scenario.name
    )
}

fn feature_path(feature: &Feature) -> String {
    feature
        .path
        .as_deref()
        .map_or_else(|| "<memory>".to_owned(), |path| path.display().to_string())
}
