use std::{collections::BTreeSet, fmt, str::FromStr};

use acacia_validation::{GherkinScenarioId, OracleClass, OracleIndependence};

use super::{AcceptanceEnvironment, ScenarioMetadata};

const SCENARIO_TAG: &str = "scenario:";
pub const GPU_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_GPU";
pub const NATIVE_FFI_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_NATIVE_FFI";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunnerCapability {
    pub environment_variable: &'static str,
    pub required_value: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ExecutionClass {
    Deterministic,
    Gpu,
    Wallclock,
    Manual,
}

impl ExecutionClass {
    pub const ALL: [Self; 4] = [
        Self::Deterministic,
        Self::Gpu,
        Self::Wallclock,
        Self::Manual,
    ];

    pub const AUTOMATED: [Self; 3] = [Self::Deterministic, Self::Gpu, Self::Wallclock];

    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Self::Deterministic => "deterministic",
            Self::Gpu => "gpu",
            Self::Wallclock => "wallclock",
            Self::Manual => "manual",
        }
    }

    pub(crate) fn parse_tag(value: &str) -> Option<Self> {
        match value {
            "deterministic" => Some(Self::Deterministic),
            "gpu" => Some(Self::Gpu),
            "wallclock" => Some(Self::Wallclock),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_automated(self) -> bool {
        !matches!(self, Self::Manual)
    }
}

impl fmt::Display for ExecutionClass {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.tag())
    }
}

impl FromStr for ExecutionClass {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse_tag(value).ok_or_else(|| {
            format!(
                "unknown execution class `{value}`; expected deterministic, gpu, wallclock, or manual"
            )
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionPartition {
    execution_class: ExecutionClass,
    scenario_ids: BTreeSet<String>,
}

impl ExecutionPartition {
    pub fn from_metadata(
        metadata: &[ScenarioMetadata],
        execution_class: ExecutionClass,
    ) -> Result<Self, String> {
        let mut inventory_ids = BTreeSet::new();
        let mut scenario_ids = BTreeSet::new();
        for scenario in metadata {
            if !inventory_ids.insert(scenario.scenario_id.as_str()) {
                return Err(format!(
                    "duplicate scenario `{}` in execution inventory",
                    scenario.scenario_id
                ));
            }
            if scenario.execution_class == execution_class {
                scenario_ids.insert(scenario.scenario_id.as_str().to_owned());
            }
        }
        if scenario_ids.is_empty() {
            return Err(format!(
                "{execution_class} execution partition contains no scenarios"
            ));
        }
        Ok(Self {
            execution_class,
            scenario_ids,
        })
    }

    #[must_use]
    pub const fn execution_class(&self) -> ExecutionClass {
        self.execution_class
    }

    #[must_use]
    pub fn scenario_ids(&self) -> &BTreeSet<String> {
        &self.scenario_ids
    }

    #[must_use]
    pub fn matches_tags(&self, tags: &[String]) -> bool {
        let scenario_ids = tags
            .iter()
            .filter_map(|tag| tag.strip_prefix(SCENARIO_TAG))
            .map(GherkinScenarioId::parse)
            .collect::<Result<Vec<_>, _>>();
        let Ok(scenario_ids) = scenario_ids else {
            return false;
        };
        let execution_classes = tags
            .iter()
            .filter_map(|tag| ExecutionClass::parse_tag(tag))
            .collect::<Vec<_>>();
        matches!(
            (scenario_ids.as_slice(), execution_classes.as_slice()),
            ([scenario_id], [execution_class])
                if self.scenario_ids.contains(scenario_id.as_str())
                    && *execution_class == self.execution_class
        )
    }
}

pub fn required_runner_capabilities(
    metadata: &[ScenarioMetadata],
    execution_class: ExecutionClass,
) -> Result<Vec<RunnerCapability>, String> {
    if !execution_class.is_automated() {
        return Err("manual execution has no automated runner capability policy".to_owned());
    }
    let partition = ExecutionPartition::from_metadata(metadata, execution_class)?;
    let mut gpu = false;
    let mut native_ffi = false;
    for scenario in metadata.iter().filter(|scenario| {
        partition
            .scenario_ids
            .contains(scenario.scenario_id.as_str())
    }) {
        match scenario.environment {
            AcceptanceEnvironment::Headless => {
                if execution_class == ExecutionClass::Gpu {
                    return Err(
                        "GPU execution requires every scenario to declare `@environment:gpu`"
                            .to_owned(),
                    );
                }
            }
            AcceptanceEnvironment::Gpu => {
                if execution_class != ExecutionClass::Gpu {
                    return Err("only GPU execution may declare the GPU environment".to_owned());
                }
                gpu = true;
            }
            AcceptanceEnvironment::Managed => {
                if execution_class == ExecutionClass::Gpu {
                    return Err(
                        "GPU execution requires every scenario to declare `@environment:gpu`"
                            .to_owned(),
                    );
                }
                native_ffi = true;
            }
            AcceptanceEnvironment::Editor
            | AcceptanceEnvironment::Network
            | AcceptanceEnvironment::Platform => {
                return Err(format!(
                    "automated {} execution does not support the `{}` environment",
                    execution_class,
                    scenario.environment.as_str()
                ));
            }
        }
    }
    let mut capabilities = Vec::new();
    if gpu {
        capabilities.push(RunnerCapability {
            environment_variable: GPU_CAPABILITY_ENV,
            required_value: "1",
        });
    }
    if native_ffi {
        capabilities.push(RunnerCapability {
            environment_variable: NATIVE_FFI_CAPABILITY_ENV,
            required_value: "1",
        });
    }
    Ok(capabilities)
}

pub fn validate_runner_capability_environment(
    capabilities: &[RunnerCapability],
) -> Result<(), String> {
    validate_runner_capability_values(capabilities, |name| std::env::var_os(name))
}

pub(super) fn validate_runner_capability_values(
    capabilities: &[RunnerCapability],
    mut value: impl FnMut(&str) -> Option<std::ffi::OsString>,
) -> Result<(), String> {
    for capability in capabilities {
        let actual = value(capability.environment_variable);
        if actual.as_deref() != Some(std::ffi::OsStr::new(capability.required_value)) {
            return Err(format!(
                "{} must equal `{}` for this acceptance execution partition",
                capability.environment_variable, capability.required_value
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_execution_environment(
    execution_class: ExecutionClass,
    environment: AcceptanceEnvironment,
    location: &str,
    violations: &mut Vec<String>,
) {
    if execution_class == ExecutionClass::Manual {
        return;
    }
    let valid = match environment {
        AcceptanceEnvironment::Headless => execution_class != ExecutionClass::Gpu,
        AcceptanceEnvironment::Gpu => execution_class == ExecutionClass::Gpu,
        AcceptanceEnvironment::Managed => execution_class != ExecutionClass::Gpu,
        AcceptanceEnvironment::Editor
        | AcceptanceEnvironment::Network
        | AcceptanceEnvironment::Platform => false,
    };
    if !valid {
        violations.push(format!(
            "{location}: automated `{execution_class}` execution cannot use \
             `@environment:{}` under the current runner capability policy",
            environment.as_str()
        ));
    }
}

pub(super) fn validate_execution_oracle(
    execution_class: ExecutionClass,
    oracle_class: OracleClass,
    independence: OracleIndependence,
    location: &str,
    violations: &mut Vec<String>,
) {
    let human_oracle = oracle_class == OracleClass::HumanReview
        && independence == OracleIndependence::IndependentHumanJudgment;
    if execution_class == ExecutionClass::Manual && !human_oracle {
        violations.push(format!(
            "{location}: manual execution requires `@oracle:human-review` and \
             `@independence:independent-human-judgment`"
        ));
    } else if execution_class.is_automated()
        && (oracle_class == OracleClass::HumanReview
            || independence == OracleIndependence::IndependentHumanJudgment)
    {
        violations.push(format!(
            "{location}: automated execution cannot claim a human-review oracle or independent \
             human judgment"
        ));
    }
}

pub(super) fn validate_retry_tags(location: &str, tags: &[String], violations: &mut Vec<String>) {
    for tag in tags {
        let normalized = tag.to_ascii_lowercase().replace(['-', '_'], ".");
        if normalized == "retry"
            || normalized.starts_with("retry(")
            || normalized.starts_with("retry.")
        {
            violations.push(format!(
                "{location}: forbidden `@{tag}` retry policy; every scenario has exactly one \
                 evidence-bearing attempt"
            ));
        }
    }
}

pub(super) fn validate_allow_skipped(
    location: &str,
    tags: &[String],
    violations: &mut Vec<String>,
) {
    for tag in tags {
        let normalized = tag.to_ascii_lowercase().replace(['-', '_'], ".");
        if normalized.starts_with("allow.skipped") {
            violations.push(format!(
                "{location}: forbidden `@{tag}` escape; skipped scenarios must fail"
            ));
        }
    }
}
