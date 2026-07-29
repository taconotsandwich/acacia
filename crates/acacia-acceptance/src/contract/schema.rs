use std::collections::HashMap;

use acacia_validation::{GherkinScenarioId, OracleClass, RequirementCriticality, RequirementId};
use cucumber::gherkin::{Feature, Scenario};

use super::{
    execution::{
        validate_allow_skipped, validate_execution_environment, validate_execution_oracle,
        validate_retry_tags,
    },
    metadata::{
        parse_canonical_seed, parse_criticality, parse_independence, AcceptanceEnvironment,
        FixedTimestep, RandomnessControl, ScenarioDeterminism,
    },
    steps::validate_scenario_step_phases,
    ExecutionClass, FeatureContractError, ScenarioMetadata,
};

const SCENARIO_TAG: &str = "scenario:";
const REQUIREMENT_TAG: &str = "requirement:";
const CRITICALITY_TAG: &str = "criticality:";
const ORACLE_TAG: &str = "oracle:";
const INDEPENDENCE_TAG: &str = "independence:";
const ENVIRONMENT_TAG: &str = "environment:";
const RANDOMNESS_TAG: &str = "randomness:";
const SEED_TAG: &str = "seed:";
const TIMESTEP_TAG: &str = "timestep:";
pub(crate) const EXECUTION_TAGS: [(&str, ExecutionClass); 4] = [
    ("deterministic", ExecutionClass::Deterministic),
    ("gpu", ExecutionClass::Gpu),
    ("wallclock", ExecutionClass::Wallclock),
    ("manual", ExecutionClass::Manual),
];
const METADATA_TAGS: [(&str, &str); 9] = [
    ("scenario ID", SCENARIO_TAG),
    ("requirement ID", REQUIREMENT_TAG),
    ("requirement criticality", CRITICALITY_TAG),
    ("oracle class", ORACLE_TAG),
    ("oracle independence", INDEPENDENCE_TAG),
    ("environment", ENVIRONMENT_TAG),
    ("randomness control", RANDOMNESS_TAG),
    ("seed", SEED_TAG),
    ("fixed timestep", TIMESTEP_TAG),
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
    validate_outline(feature, scenario, &location, violations);
    validate_scenario_step_phases(scenario, &location, violations);

    let scenario_id = metadata_value(
        &scenario.tags,
        "scenario ID",
        SCENARIO_TAG,
        &location,
        violations,
    );
    let requirement_id = metadata_value(
        &scenario.tags,
        "requirement ID",
        REQUIREMENT_TAG,
        &location,
        violations,
    );
    let criticality = metadata_value(
        &scenario.tags,
        "requirement criticality",
        CRITICALITY_TAG,
        &location,
        violations,
    );
    let oracle = metadata_value(
        &scenario.tags,
        "oracle class",
        ORACLE_TAG,
        &location,
        violations,
    );
    let independence = metadata_value(
        &scenario.tags,
        "oracle independence",
        INDEPENDENCE_TAG,
        &location,
        violations,
    );
    let environment = metadata_value(
        &scenario.tags,
        "environment",
        ENVIRONMENT_TAG,
        &location,
        violations,
    );
    let execution_class = execution_class(&scenario.tags, &location, violations);

    let scenario_id = scenario_id.and_then(|value| match GherkinScenarioId::parse(value) {
        Ok(id) => Some(id),
        Err(error) => {
            violations.push(format!("{location}: {error}"));
            None
        }
    });
    let requirement_id = requirement_id.and_then(|value| match RequirementId::parse(value) {
        Ok(id) => Some(id),
        Err(error) => {
            violations.push(format!(
                "{location}: malformed requirement ID `{value}`: {error}"
            ));
            None
        }
    });
    let criticality = criticality.and_then(|value| {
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
    });
    let oracle_class = oracle.and_then(|value| match value.parse::<OracleClass>() {
        Ok(class) => Some(class),
        Err(error) => {
            violations.push(format!("{location}: {error}"));
            None
        }
    });
    let oracle_independence = independence.and_then(|value| {
        let parsed = parse_independence(value);
        if parsed.is_none() {
            violations.push(format!("{location}: unknown oracle independence `{value}`"));
        }
        parsed
    });
    let environment = environment.and_then(|value| {
        let parsed = AcceptanceEnvironment::parse(value);
        if parsed.is_none() {
            violations.push(format!(
                "{location}: unknown acceptance environment `{value}`"
            ));
        }
        parsed
    });
    let (determinism, determinism_valid) =
        parse_determinism(&scenario.tags, execution_class, &location, violations);

    if let (Some(execution_class), Some(oracle_class), Some(oracle_independence)) =
        (execution_class, oracle_class, oracle_independence)
    {
        validate_execution_oracle(
            execution_class,
            oracle_class,
            oracle_independence,
            &location,
            violations,
        );
    }
    if let (Some(execution_class), Some(environment)) = (execution_class, environment) {
        validate_execution_environment(execution_class, environment, &location, violations);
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
        Some(environment),
        Some(execution_class),
        Some(source_path),
        Some(source_line),
        true,
    ) = (
        scenario_id,
        requirement_id,
        criticality,
        oracle_class,
        oracle_independence,
        environment,
        execution_class,
        source_path,
        source_line,
        determinism_valid,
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
            environment,
            execution_class,
            determinism,
        });
    }
}

fn parse_determinism(
    tags: &[String],
    execution_class: Option<ExecutionClass>,
    location: &str,
    violations: &mut Vec<String>,
) -> (ScenarioDeterminism, bool) {
    let randomness = optional_metadata_value(
        tags,
        "randomness control",
        RANDOMNESS_TAG,
        location,
        violations,
    );
    let seed = optional_metadata_value(tags, "seed", SEED_TAG, location, violations);
    let timestep =
        optional_metadata_value(tags, "fixed timestep", TIMESTEP_TAG, location, violations);
    let raw_randomness = randomness.as_ref().ok().and_then(|value| *value);
    let raw_seed = seed.as_ref().ok().and_then(|value| *value);
    let raw_timestep = timestep.as_ref().ok().and_then(|value| *value);
    let mut valid = randomness.is_ok() && seed.is_ok() && timestep.is_ok();

    let parsed_randomness = raw_randomness.and_then(|value| {
        if value == "none" {
            Some(RandomnessControl::None)
        } else {
            valid = false;
            violations.push(format!(
                "{location}: unknown randomness control `{value}`; expected `@randomness:none`"
            ));
            None
        }
    });
    let parsed_seed = raw_seed.and_then(|value| match parse_canonical_seed(value) {
        Ok(seed) => Some(RandomnessControl::Seed(seed)),
        Err(error) => {
            valid = false;
            violations.push(format!("{location}: malformed seed `{value}`: {error}"));
            None
        }
    });
    if raw_randomness.is_some() && raw_seed.is_some() {
        valid = false;
        violations.push(format!(
            "{location}: `@randomness:none` and `@seed:<u64>` are mutually exclusive"
        ));
    }
    let parsed_timestep = raw_timestep.and_then(|value| match FixedTimestep::parse(value) {
        Ok(timestep) => Some(timestep),
        Err(error) => {
            valid = false;
            violations.push(format!(
                "{location}: malformed fixed timestep `{value}`: {error}"
            ));
            None
        }
    });
    if execution_class == Some(ExecutionClass::Deterministic)
        && raw_seed.is_none()
        && raw_timestep.is_none()
    {
        valid = false;
        violations.push(format!(
            "{location}: deterministic scenario requires `@seed:<u64>` and/or a canonical \
             `@timestep:<numerator>/<denominator>`"
        ));
    }

    (
        ScenarioDeterminism {
            randomness: parsed_seed.or(parsed_randomness),
            fixed_timestep: parsed_timestep,
        },
        valid,
    )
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
    match optional_metadata_value(tags, name, prefix, location, violations) {
        Ok(Some(value)) => Some(value),
        Ok(None) => {
            violations.push(format!("{location}: missing {name} tag `@{prefix}<value>`"));
            None
        }
        Err(()) => None,
    }
}

fn optional_metadata_value<'tags>(
    tags: &'tags [String],
    name: &str,
    prefix: &str,
    location: &str,
    violations: &mut Vec<String>,
) -> Result<Option<&'tags str>, ()> {
    let values = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix(prefix))
        .collect::<Vec<_>>();
    match values.as_slice() {
        [] => Ok(None),
        [""] => {
            violations.push(format!("{location}: {name} tag has an empty value"));
            Err(())
        }
        [value] => Ok(Some(*value)),
        _ => {
            violations.push(format!(
                "{location}: duplicate {name} tags; at most one is permitted"
            ));
            Err(())
        }
    }
}

fn execution_class(
    tags: &[String],
    location: &str,
    violations: &mut Vec<String>,
) -> Option<ExecutionClass> {
    let matches = tags
        .iter()
        .filter_map(|tag| {
            EXECUTION_TAGS
                .iter()
                .find_map(|(expected, class)| (tag == expected).then_some(*class))
        })
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [] => {
            violations.push(format!(
                "{location}: missing execution class; declare exactly one of `@deterministic`, \
                 `@gpu`, `@wallclock`, or `@manual`"
            ));
            None
        }
        [class] => Some(*class),
        _ => {
            violations.push(format!(
                "{location}: duplicate or conflicting execution classes; declare exactly one of \
                 `@deterministic`, `@gpu`, `@wallclock`, or `@manual`"
            ));
            None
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
    for (name, prefix) in METADATA_TAGS {
        if tags.iter().any(|tag| tag.starts_with(prefix)) {
            violations.push(format!(
                "{location}: {name} metadata must be declared on each scenario, not on a {scope}"
            ));
        }
    }
    if EXECUTION_TAGS
        .iter()
        .any(|(execution_tag, _)| tags.iter().any(|tag| tag == execution_tag))
    {
        violations.push(format!(
            "{location}: execution class must be declared on each scenario, not on a {scope}"
        ));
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
