use std::{
    collections::{BTreeSet, HashMap},
    ffi::OsStr,
    fs,
    io::Read as _,
    path::{Path, PathBuf},
};

use cucumber::gherkin::{Feature, GherkinEnv, Scenario};

use super::super::execution_identity::{ScenarioCaseId, valid_case_id};
use super::{
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget, RandomnessControl,
    ScenarioAdapter, ScenarioCapability, ScenarioCaseMetadata, ScenarioId, ScenarioMetadata, parse_canonical_seed,
    platform_binding_violations,
};

const SCENARIO_TAG: &str = "scenario:";
const AUTOMATION_TAG: &str = "automation:";
const CLOCK_TAG: &str = "clock:";
const TIMESTEP_TAG: &str = "timestep:";
const RANDOMNESS_TAG: &str = "randomness:";
const SEED_TAG: &str = "seed:";
const ENVIRONMENT_TAG: &str = "environment:";
const TARGET_TAG: &str = "target:";
const ADAPTER_TAG: &str = "adapter:";
const CAPABILITY_TAG: &str = "capability:";
const EXECUTION_TAGS: [(&str, &str); 10] = [
    ("scenario ID", SCENARIO_TAG),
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

/// Parse every `.feature` file beneath `path` in deterministic path order.
pub fn load_features(path: impl AsRef<Path>) -> Result<Vec<Feature>, String> {
    let path = path.as_ref();
    let mut paths = Vec::new();
    collect_feature_paths(path, &mut paths)?;
    paths.sort();
    if paths.is_empty() {
        return Err(format!("no .feature files found beneath {}", path.display()));
    }

    let mut canonical_paths = BTreeSet::new();
    let mut features = Vec::with_capacity(paths.len());
    for path in paths {
        let source_path =
            fs::canonicalize(&path).map_err(|error| format!("resolve feature {}: {error}", path.display()))?;
        if !canonical_paths.insert(source_path.clone()) {
            return Err(format!(
                "feature source {} appears more than once",
                source_path.display()
            ));
        }
        let mut file =
            fs::File::open(&source_path).map_err(|error| format!("open feature {}: {error}", source_path.display()))?;
        if !file
            .metadata()
            .map_err(|error| format!("inspect feature {}: {error}", source_path.display()))?
            .is_file()
        {
            return Err(format!(
                "feature source {} is not a regular file",
                source_path.display()
            ));
        }
        let mut contents = Vec::new();
        file.read_to_end(&mut contents)
            .map_err(|error| format!("read feature {}: {error}", source_path.display()))?;
        let text = std::str::from_utf8(&contents)
            .map_err(|error| format!("feature source {} is not valid UTF-8: {error}", source_path.display()))?;
        let mut feature = Feature::parse(text, GherkinEnv::default())
            .map_err(|error| format!("parse {}: {error}", source_path.display()))?;
        feature.path = Some(source_path);
        features.push(feature);
    }
    Ok(features)
}

fn collect_feature_paths(path: &Path, paths: &mut Vec<PathBuf>) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| format!("inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!("feature input {} is a symbolic link", path.display()));
    }
    if metadata.is_file() {
        if path.extension() != Some(OsStr::new("feature")) {
            return Err(format!("feature input {} is not a .feature file", path.display()));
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

    let entries = fs::read_dir(path).map_err(|error| format!("read feature directory {}: {error}", path.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read entry beneath {}: {error}", path.display()))?;
        let entry_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", entry_path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "feature inventory entry {} is a symbolic link",
                entry_path.display()
            ));
        }
        if file_type.is_dir() {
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

pub fn parse_feature_metadata(features: &[Feature]) -> Result<Vec<ScenarioMetadata>, String> {
    let mut violations = Vec::new();
    let mut metadata = Vec::new();
    let mut scenario_ids = HashMap::<ScenarioId, String>::new();
    let mut scenario_count = 0usize;

    for feature in features {
        validate_non_scenario_tags(feature, "feature", &feature.tags, &mut violations);
        for scenario in &feature.scenarios {
            scenario_count += 1;
            parse_scenario(feature, scenario, &mut scenario_ids, &mut metadata, &mut violations);
        }
        for rule in &feature.rules {
            validate_non_scenario_tags(feature, "rule", &rule.tags, &mut violations);
            for scenario in &rule.scenarios {
                scenario_count += 1;
                parse_scenario(feature, scenario, &mut scenario_ids, &mut metadata, &mut violations);
            }
        }
    }

    if scenario_count == 0 {
        violations.push("feature suite contains no scenarios".to_owned());
    }
    if violations.is_empty() {
        Ok(metadata)
    } else {
        Err(format!(
            "Gherkin execution metadata validation found {} violation(s):\n- {}",
            violations.len(),
            violations.join("\n- ")
        ))
    }
}

fn parse_scenario(
    feature: &Feature,
    scenario: &Scenario,
    scenario_ids: &mut HashMap<ScenarioId, String>,
    metadata: &mut Vec<ScenarioMetadata>,
    violations: &mut Vec<String>,
) {
    let location = scenario_location(feature, scenario);
    let cases = parse_outline(feature, scenario, &location, violations);

    let scenario_id = parse_scenario_id(
        metadata_value(&scenario.tags, "scenario ID", SCENARIO_TAG, &location, violations),
        &location,
        violations,
    );
    let automation = parse_automation(
        metadata_value(&scenario.tags, "automation", AUTOMATION_TAG, &location, violations),
        &location,
        violations,
    );
    let environment = parse_environment(
        metadata_value(&scenario.tags, "environment", ENVIRONMENT_TAG, &location, violations),
        &location,
        violations,
    );
    let clock = parse_clock(&scenario.tags, &location, violations);
    let randomness = parse_randomness(&scenario.tags, &location, violations);
    let platform_target = parse_platform_target(&scenario.tags, &location, violations);
    let adapters = parse_adapters(&scenario.tags, &location, violations);
    let capabilities = parse_capabilities(&scenario.tags, &location, violations);

    if let (Some(environment), Some(adapters), Some(capabilities)) =
        (environment, adapters.as_ref(), capabilities.as_ref())
    {
        for violation in platform_binding_violations(environment, platform_target, adapters, capabilities) {
            violations.push(format!("{location}: {violation}"));
        }
    }
    if let Some(id) = scenario_id.as_ref() {
        if let Some(first_location) = scenario_ids.get(id) {
            violations.push(format!(
                "{location}: duplicate scenario ID `{id}` first declared at {first_location}"
            ));
        } else {
            scenario_ids.insert(id.clone(), location);
        }
    }

    if let (
        Some(scenario_id),
        Some(automation),
        Some(clock),
        Some(randomness),
        Some(environment),
        Some(adapters),
        Some(capabilities),
    ) = (
        scenario_id,
        automation,
        clock,
        randomness,
        environment,
        adapters,
        capabilities,
    ) {
        metadata.push(ScenarioMetadata {
            scenario_id,
            cases,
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

fn parse_outline(
    feature: &Feature,
    scenario: &Scenario,
    location: &str,
    violations: &mut Vec<String>,
) -> Vec<ScenarioCaseMetadata> {
    let keyword = scenario.keyword.trim();
    let is_outline = match keyword {
        "Scenario" if scenario.examples.is_empty() => false,
        "Scenario" => {
            violations.push(format!(
                "{location}: `Scenario` must not declare Examples; use `Scenario Outline`"
            ));
            true
        }
        "Scenario Outline" => {
            if scenario.examples.is_empty() {
                violations.push(format!(
                    "{location}: Scenario Outline requires at least one Examples table"
                ));
            }
            true
        }
        _ => {
            violations.push(format!(
                "{location}: noncanonical scenario keyword `{keyword}`; expected `Scenario` or \
                 `Scenario Outline`"
            ));
            !scenario.examples.is_empty()
        }
    };
    if !is_outline {
        return Vec::new();
    }
    let mut case_ids = HashMap::<String, usize>::new();
    let mut cases = Vec::new();
    let mut row_ordinal = 0usize;
    for (examples_index, examples) in scenario.examples.iter().enumerate() {
        validate_non_scenario_tags(feature, "examples", &examples.tags, violations);
        let examples_location = format!("{location}: Examples table {}", examples_index + 1);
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
        let mut header_columns = HashMap::new();
        let duplicate_header = header.iter().enumerate().find_map(|(index, name)| {
            header_columns
                .insert(name.as_str(), index)
                .map(|first_index| (name, first_index, index))
        });
        if let Some((name, first_index, duplicate_index)) = duplicate_header {
            violations.push(format!(
                "{examples_location}: duplicate Examples header `{name}` in columns {} and {}",
                first_index + 1,
                duplicate_index + 1
            ));
            continue;
        }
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
            violations.push(format!("{examples_location}: Examples requires at least one data row"));
        }
        for row in rows {
            let Some(next_ordinal) = row_ordinal.checked_add(1) else {
                violations.push(format!("{examples_location}: Scenario Outline row ordinal overflowed"));
                continue;
            };
            row_ordinal = next_ordinal;
            let row_location = format!("{examples_location}, Scenario Outline row {row_ordinal}");
            if row.len() != header.len() {
                violations.push(format!(
                    "{row_location}: Examples row has {} cells but its header has {}",
                    row.len(),
                    header.len()
                ));
                continue;
            }
            let case_id = &row[*case_column];
            if !valid_case_id(case_id) {
                violations.push(format!(
                    "{row_location}: malformed Scenario Outline case_id `{case_id}`; expected \
                     nonempty lowercase kebab-case"
                ));
                continue;
            }
            if let Some(first_ordinal) = case_ids.insert(case_id.clone(), row_ordinal) {
                violations.push(format!(
                    "{row_location}: duplicate Scenario Outline case_id `{case_id}` first \
                     declared at Scenario Outline row {first_ordinal}"
                ));
                continue;
            }
            match ScenarioCaseId::parse(case_id.clone()) {
                Ok(case_id) => match ScenarioCaseMetadata::new(case_id, row_ordinal) {
                    Ok(case) => cases.push(case),
                    Err(error) => violations.push(format!("{row_location}: {error}")),
                },
                Err(error) => violations.push(format!("{row_location}: {error}")),
            }
        }
    }
    cases
}

fn parse_scenario_id(value: Option<&str>, location: &str, violations: &mut Vec<String>) -> Option<ScenarioId> {
    value.and_then(|value| match ScenarioId::parse(value) {
        Ok(id) => Some(id),
        Err(error) => {
            violations.push(format!("{location}: {error}"));
            None
        }
    })
}

fn parse_automation(value: Option<&str>, location: &str, violations: &mut Vec<String>) -> Option<AutomationMode> {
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

fn parse_environment(
    value: Option<&str>,
    location: &str,
    violations: &mut Vec<String>,
) -> Option<AcceptanceEnvironment> {
    value.and_then(|value| {
        let parsed = AcceptanceEnvironment::parse(value);
        if parsed.is_none() {
            violations.push(format!("{location}: unknown acceptance environment `{value}`"));
        }
        parsed
    })
}

fn parse_platform_target(tags: &[String], location: &str, violations: &mut Vec<String>) -> Option<PlatformTarget> {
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

fn parse_clock(tags: &[String], location: &str, violations: &mut Vec<String>) -> Option<ClockControl> {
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
            violations.push(format!("{location}: malformed fixed timestep `{value}`: {error}"));
            None
        }
    }
}

fn parse_randomness(tags: &[String], location: &str, violations: &mut Vec<String>) -> Option<RandomnessControl> {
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

fn parse_adapters(tags: &[String], location: &str, violations: &mut Vec<String>) -> Option<BTreeSet<ScenarioAdapter>> {
    let values = prefixed_values(tags, ADAPTER_TAG);
    if values.is_empty() {
        violations.push(format!("{location}: missing adapter tag `@adapter:<canonical-value>`"));
        return None;
    }
    parse_set(values, "adapter", ScenarioAdapter::parse, location, violations)
}

fn parse_capabilities(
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
        } else if !raw.insert(value) {
            violations.push(format!("{location}: duplicate {name} tag `{value}`"));
            valid = false;
        } else if let Some(item) = parse(value) {
            parsed.insert(item);
        } else {
            violations.push(format!("{location}: unknown {name} `{value}`"));
            valid = false;
        }
    }
    valid.then_some(parsed)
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
            violations.push(format!("{location}: duplicate {name} tags; exactly one is required"));
            None
        }
    }
}

fn prefixed_values<'tags>(tags: &'tags [String], prefix: &str) -> Vec<&'tags str> {
    tags.iter().filter_map(|tag| tag.strip_prefix(prefix)).collect()
}

fn validate_non_scenario_tags(feature: &Feature, scope: &str, tags: &[String], violations: &mut Vec<String>) {
    let location = feature_location(feature);
    for (name, prefix) in EXECUTION_TAGS {
        if tags.iter().any(|tag| tag.starts_with(prefix)) {
            violations.push(format!(
                "{location}: {name} metadata must be declared on each scenario, not on a {scope}"
            ));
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
    format!("{path}:{}: scenario `{}`", scenario.position.line, scenario.name)
}
