mod execution;
mod metadata;

use std::{
    collections::HashMap,
    ffi::OsStr,
    fmt, fs,
    path::{Path, PathBuf},
};

use acacia_validation::{OracleClass, RequirementCriticality, RequirementId};
use cucumber::{
    feature::Ext as _,
    gherkin::{Feature, GherkinEnv, Scenario, Step, StepType},
    step::Collection,
};

pub use execution::{
    required_runner_capabilities, validate_runner_capability_environment, ExecutionClass,
    ExecutionPartition, RunnerCapability, GPU_CAPABILITY_ENV, NATIVE_FFI_CAPABILITY_ENV,
};
use execution::{
    validate_allow_skipped, validate_execution_environment, validate_execution_oracle,
    validate_retry_tags,
};
pub(crate) use metadata::{
    criticality_tag, independence_tag, parse_criticality, parse_independence,
};
pub use metadata::{AcceptanceEnvironment, ScenarioMetadata};

const SCENARIO_TAG: &str = "scenario:";
const REQUIREMENT_TAG: &str = "requirement:";
const CRITICALITY_TAG: &str = "criticality:";
const ORACLE_TAG: &str = "oracle:";
const INDEPENDENCE_TAG: &str = "independence:";
const ENVIRONMENT_TAG: &str = "environment:";
const EXECUTION_TAGS: [(&str, ExecutionClass); 4] = [
    ("deterministic", ExecutionClass::Deterministic),
    ("gpu", ExecutionClass::Gpu),
    ("wallclock", ExecutionClass::Wallclock),
    ("manual", ExecutionClass::Manual),
];
const METADATA_TAGS: [(&str, &str); 6] = [
    ("scenario ID", SCENARIO_TAG),
    ("requirement ID", REQUIREMENT_TAG),
    ("requirement criticality", CRITICALITY_TAG),
    ("oracle class", ORACLE_TAG),
    ("oracle independence", INDEPENDENCE_TAG),
    ("environment", ENVIRONMENT_TAG),
];

/// All violations found in one feature-suite preflight.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureContractError {
    violations: Vec<String>,
}

impl FeatureContractError {
    #[must_use]
    pub fn violations(&self) -> &[String] {
        &self.violations
    }
}

impl fmt::Display for FeatureContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            formatter,
            "Gherkin contract validation found {} violation(s):",
            self.violations.len()
        )?;
        for violation in &self.violations {
            writeln!(formatter, "- {violation}")?;
        }
        Ok(())
    }
}

impl std::error::Error for FeatureContractError {}

/// Parse every `.feature` file beneath `path` in deterministic path order.
pub fn load_features(path: impl AsRef<Path>) -> Result<Vec<Feature>, String> {
    let path = path.as_ref();
    let mut paths = Vec::new();
    collect_feature_paths(path, &mut paths)?;
    paths.sort();

    if paths.is_empty() {
        return Err(format!(
            "no .feature files found beneath {}",
            path.display()
        ));
    }

    paths
        .into_iter()
        .map(|feature_path| {
            Feature::parse_path(&feature_path, GherkinEnv::default())
                .map_err(|error| format!("parse {}: {error}", feature_path.display()))
        })
        .collect()
}

fn collect_feature_paths(path: &Path, paths: &mut Vec<PathBuf>) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "feature input {} is a symbolic link",
            path.display()
        ));
    }
    if metadata.is_file() {
        if path.extension() != Some(OsStr::new("feature")) {
            return Err(format!(
                "feature input {} is not a .feature file",
                path.display()
            ));
        }
        paths.push(path.to_path_buf());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Err(format!(
            "feature input {} is neither a file nor a directory",
            path.display()
        ));
    }

    let entries = fs::read_dir(path)
        .map_err(|error| format!("read feature directory {}: {error}", path.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("read entry beneath {}: {error}", path.display()))?;
        let entry_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", entry_path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "feature inventory entry {} is a symbolic link",
                entry_path.display()
            ));
        } else if file_type.is_dir() {
            collect_feature_paths(&entry_path, paths)?;
        } else if file_type.is_file() && entry_path.extension() == Some(OsStr::new("feature")) {
            paths.push(entry_path);
        } else if !file_type.is_file() {
            return Err(format!(
                "feature inventory entry {} is neither a regular file nor a directory",
                entry_path.display()
            ));
        }
    }
    Ok(())
}

/// Validate scenario-local identity, qualification, oracle, and execution tags.
pub fn validate_feature_metadata(
    features: &[Feature],
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    let mut violations = Vec::new();
    let mut metadata = Vec::new();
    let mut scenario_ids = HashMap::<String, String>::new();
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
        Err(FeatureContractError { violations })
    }
}

fn validate_scenario(
    feature: &Feature,
    scenario: &Scenario,
    scenario_ids: &mut HashMap<String, String>,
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
    if scenario.keyword.trim() != "Scenario" || !scenario.examples.is_empty() {
        violations.push(format!(
            "{location}: Scenario Outlines and Examples are unsupported until every expanded row \
             has a distinct authored scenario ID"
        ));
    }
    for examples in &scenario.examples {
        validate_non_scenario_tags(feature, "examples", &examples.tags, violations);
    }

    if scenario.steps.is_empty() {
        violations.push(format!("{location}: scenario has no executable steps"));
    } else if !scenario.steps.iter().any(|step| step.ty == StepType::Then) {
        violations.push(format!("{location}: scenario has no Then assertion"));
    }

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

    let scenario_id = scenario_id.and_then(|value| {
        if valid_kebab_id(value) {
            Some(value.to_owned())
        } else {
            violations.push(format!(
                "{location}: malformed scenario ID `{value}`; expected lowercase kebab-case"
            ));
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
        });
    }
}

fn metadata_value<'tags>(
    tags: &'tags [String],
    name: &str,
    prefix: &str,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<&'tags str> {
    let values = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix(prefix))
        .collect::<Vec<_>>();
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
                "{location}: missing execution class; declare exactly one of \
                 `@deterministic`, `@gpu`, `@wallclock`, or `@manual`"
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
    let location = feature_location(feature);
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

pub(crate) fn valid_kebab_id(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .as_bytes()
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// Require every authored step to resolve to exactly one registered step.
pub fn validate_step_definitions<World>(
    features: &[Feature],
    collection: &Collection<World>,
) -> Result<(), FeatureContractError> {
    let mut violations = Vec::new();
    for feature in features {
        let feature = match feature.clone().expand_examples() {
            Ok(feature) => feature,
            Err(error) => {
                violations.push(format!(
                    "{}: scenario examples cannot be expanded: {error}",
                    feature_location(feature)
                ));
                continue;
            }
        };
        if let Some(background) = &feature.background {
            validate_steps(
                &feature,
                &format!("feature background `{}`", background.name),
                &background.steps,
                collection,
                &mut violations,
            );
        }
        for scenario in &feature.scenarios {
            validate_steps(
                &feature,
                &format!("scenario `{}`", scenario.name),
                &scenario.steps,
                collection,
                &mut violations,
            );
        }
        for rule in &feature.rules {
            if let Some(background) = &rule.background {
                validate_steps(
                    &feature,
                    &format!("rule `{}` background `{}`", rule.name, background.name),
                    &background.steps,
                    collection,
                    &mut violations,
                );
            }
            for scenario in &rule.scenarios {
                validate_steps(
                    &feature,
                    &format!("rule `{}` scenario `{}`", rule.name, scenario.name),
                    &scenario.steps,
                    collection,
                    &mut violations,
                );
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(FeatureContractError { violations })
    }
}

fn validate_steps<World>(
    feature: &Feature,
    owner: &str,
    steps: &[Step],
    collection: &Collection<World>,
    violations: &mut Vec<String>,
) {
    for step in steps {
        let location = format!(
            "{}:{}",
            feature
                .path
                .as_deref()
                .map_or_else(|| "<memory>".to_owned(), |path| path.display().to_string()),
            step.position.line
        );
        match collection.find(step) {
            Ok(Some(_)) => {}
            Ok(None) => violations.push(format!(
                "{location}: undefined {:?} step `{}` in {owner}",
                step.ty, step.value
            )),
            Err(error) => violations.push(format!(
                "{location}: ambiguous {:?} step `{}` in {owner}: {error}",
                step.ty, step.value
            )),
        }
    }
}

/// Validate metadata and registry resolution as one pre-execution contract.
pub fn validate_feature_suite<World>(
    features: &[Feature],
    collection: &Collection<World>,
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    let metadata_result = validate_feature_metadata(features);
    let step_result = validate_step_definitions(features, collection);
    match (metadata_result, step_result) {
        (Ok(metadata), Ok(())) => Ok(metadata),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(mut metadata_error), Err(step_error)) => {
            metadata_error.violations.extend(step_error.violations);
            Err(metadata_error)
        }
    }
}

fn feature_location(feature: &Feature) -> String {
    feature.path.as_deref().map_or_else(
        || format!("<memory>:{}", feature.position.line),
        |path| format!("{}:{}", path.display(), feature.position.line),
    )
}

fn scenario_location(feature: &Feature, scenario: &Scenario) -> String {
    let path = feature
        .path
        .as_deref()
        .map_or_else(|| "<memory>".to_owned(), |path| path.display().to_string());
    format!(
        "{path}:{}: scenario `{}`",
        scenario.position.line, scenario.name
    )
}

#[cfg(test)]
mod tests;
