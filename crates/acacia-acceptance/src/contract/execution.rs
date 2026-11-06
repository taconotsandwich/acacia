mod capability_plan;
#[cfg(test)]
#[path = "../tests/contract/execution/capability_plan_tests/mod.rs"]
mod capability_plan_tests;
#[cfg(test)]
#[path = "../tests/contract/execution/partition_tests/mod.rs"]
mod partition_tests;
mod preflight;
mod probes;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use acacia_validation::{GherkinScenarioId, OracleClass, OracleIndependence};

use super::{
    AcceptanceEnvironment, AutomationMode, PlatformTarget, ReviewedFeatureCorpus,
    ScenarioCapability, ScenarioExecutionId, ScenarioMetadata, ScenarioReviewStatus,
};

pub use capability_plan::{
    CapabilityExecutionDecision, CapabilityExecutionPlan, plan_runner_capability_environment,
};
#[cfg(test)]
pub(crate) use preflight::preflight_runner_capability_values;
pub(crate) use preflight::{
    AndroidNdkExecutableIdentities, AndroidToolchainOwner, BareToolchainOwner, TargetDeviceOwner,
    WebToolchainOwner,
};
pub use preflight::{
    COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID, CapabilityPreflightError, CapabilityPreflightOutcome,
    CapabilityPreflightReason, CapabilityPreflightStatus, CapabilityPreflightSummary,
    CapabilityProbeFacts, CapabilityProbeLease, CapabilityProbeRegistry,
    CompleteDescendantContainmentFacts, ProcessContainmentBackend,
    preflight_runner_capability_environment, validate_runner_capability_declaration_environment,
    validate_runner_capability_environment,
};
pub use probes::{HostCapabilityProbeCollectionError, collect_host_capability_probes};

const SCENARIO_TAG: &str = "scenario:";
const AUTOMATION_TAG: &str = "automation:";
const ENVIRONMENT_TAG: &str = "environment:";
const TARGET_TAG: &str = "target:";
const LEGACY_EXECUTION_TAGS: [&str; 4] = ["deterministic", "gpu", "wallclock", "manual"];

pub const GPU_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_GPU";
pub const UNIX_EDITOR_HOST_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_UNIX_EDITOR_HOST";
pub const COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV: &str =
    "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT";
pub const NATIVE_FFI_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_NATIVE_FFI";
pub const DOTNET_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_DOTNET";
pub const NATIVEAOT_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_NATIVEAOT";
pub const ANDROID_TOOLCHAIN_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_ANDROID_TOOLCHAIN";
pub const WEB_TOOLCHAIN_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_WEB_TOOLCHAIN";
pub const BARE_TOOLCHAIN_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_BARE_TOOLCHAIN";
pub const TARGET_DEVICE_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_TARGET_DEVICE";
pub const TARGET_DEVICE_RUNNER_PATH_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH";
pub const ANDROID_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID";
pub const IOS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_IOS_DEVICE_ID";
pub const WINDOWS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_WINDOWS_DEVICE_ID";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunnerCapability {
    pub capability: ScenarioCapability,
    pub environment_variable: &'static str,
    pub required_value: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ExecutionTarget {
    automation: AutomationMode,
    environment: AcceptanceEnvironment,
    platform_target: Option<PlatformTarget>,
}

impl ExecutionTarget {
    #[must_use]
    pub const fn new(automation: AutomationMode, environment: AcceptanceEnvironment) -> Self {
        assert!(
            !matches!(environment, AcceptanceEnvironment::Platform),
            "platform execution targets require ExecutionTarget::for_platform"
        );
        Self {
            automation,
            environment,
            platform_target: None,
        }
    }

    #[must_use]
    pub const fn for_platform(automation: AutomationMode, platform_target: PlatformTarget) -> Self {
        Self {
            automation,
            environment: AcceptanceEnvironment::Platform,
            platform_target: Some(platform_target),
        }
    }

    #[must_use]
    pub(crate) const fn from_metadata(metadata: &ScenarioMetadata) -> Self {
        match metadata.platform_target {
            Some(platform_target) => Self::for_platform(metadata.automation, platform_target),
            None => Self::new(metadata.automation, metadata.environment),
        }
    }

    #[must_use]
    pub const fn automation(self) -> AutomationMode {
        self.automation
    }

    #[must_use]
    pub const fn environment(self) -> AcceptanceEnvironment {
        self.environment
    }

    #[must_use]
    pub const fn platform_target(self) -> Option<PlatformTarget> {
        self.platform_target
    }

    #[must_use]
    pub const fn is_automated(self) -> bool {
        matches!(self.automation, AutomationMode::Automated)
    }

    #[must_use]
    pub fn matches(self, metadata: &ScenarioMetadata) -> bool {
        metadata.automation == self.automation
            && metadata.environment == self.environment
            && metadata.platform_target == self.platform_target
    }
}

impl fmt::Display for ExecutionTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.automation, self.environment)?;
        if let Some(platform_target) = self.platform_target {
            write!(formatter, "/{platform_target}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionPartition {
    target: ExecutionTarget,
    scenario_ids: BTreeSet<String>,
    execution_ids: BTreeSet<ScenarioExecutionId>,
    execution_capabilities: BTreeMap<ScenarioExecutionId, BTreeSet<ScenarioCapability>>,
}

impl ExecutionPartition {
    pub fn from_reviewed(
        reviewed: &ReviewedFeatureCorpus,
        target: ExecutionTarget,
    ) -> Result<Self, String> {
        let approved = reviewed
            .catalog()
            .entries()
            .iter()
            .filter(|entry| entry.review_status() == ScenarioReviewStatus::Approved)
            .map(|entry| entry.scenario_id())
            .collect::<BTreeSet<_>>();
        Self::from_metadata_with_approval(reviewed.metadata(), target, &approved)
    }

    #[cfg(test)]
    pub(crate) fn from_metadata(
        metadata: &[ScenarioMetadata],
        target: ExecutionTarget,
    ) -> Result<Self, String> {
        let approved = metadata
            .iter()
            .map(|scenario| &scenario.scenario_id)
            .collect::<BTreeSet<_>>();
        let partition = Self::from_metadata_with_approval(metadata, target, &approved)?;
        if partition.execution_ids.is_empty() {
            return Err(format!(
                "{target} execution partition contains no approved scenarios"
            ));
        }
        Ok(partition)
    }

    fn from_metadata_with_approval(
        metadata: &[ScenarioMetadata],
        target: ExecutionTarget,
        approved: &BTreeSet<&GherkinScenarioId>,
    ) -> Result<Self, String> {
        let mut inventory_ids = BTreeSet::new();
        let mut inventory_execution_ids = BTreeSet::new();
        let mut scenario_ids = BTreeSet::new();
        let mut execution_ids = BTreeSet::new();
        let mut execution_capabilities = BTreeMap::new();
        for scenario in metadata {
            if !inventory_ids.insert(scenario.scenario_id.as_str()) {
                return Err(format!(
                    "duplicate scenario `{}` in execution inventory",
                    scenario.scenario_id
                ));
            }
            let scenario_execution_ids = scenario.execution_ids();
            for execution_id in &scenario_execution_ids {
                if !inventory_execution_ids.insert(execution_id.clone()) {
                    return Err(format!(
                        "duplicate execution identity `{execution_id}` in execution inventory"
                    ));
                }
            }
            if approved.contains(&scenario.scenario_id) && target.matches(scenario) {
                scenario_ids.insert(scenario.scenario_id.to_string());
                for execution_id in scenario_execution_ids {
                    execution_ids.insert(execution_id.clone());
                    execution_capabilities.insert(execution_id, scenario.capabilities.clone());
                }
            }
        }
        Ok(Self {
            target,
            scenario_ids,
            execution_ids,
            execution_capabilities,
        })
    }

    #[must_use]
    pub const fn target(&self) -> ExecutionTarget {
        self.target
    }

    #[must_use]
    pub fn scenario_ids(&self) -> &BTreeSet<String> {
        &self.scenario_ids
    }

    #[must_use]
    pub const fn execution_ids(&self) -> &BTreeSet<ScenarioExecutionId> {
        &self.execution_ids
    }

    #[must_use]
    pub fn matches_tags(&self, tags: &[String]) -> bool {
        if tags
            .iter()
            .any(|tag| LEGACY_EXECUTION_TAGS.contains(&tag.as_str()))
        {
            return false;
        }
        let scenario_ids = tags
            .iter()
            .filter_map(|tag| tag.strip_prefix(SCENARIO_TAG))
            .map(GherkinScenarioId::parse)
            .collect::<Result<Vec<_>, _>>();
        let Ok(scenario_ids) = scenario_ids else {
            return false;
        };
        let automation = tags
            .iter()
            .filter_map(|tag| tag.strip_prefix(AUTOMATION_TAG))
            .map(|value| AutomationMode::parse(value).ok_or(value))
            .collect::<Result<Vec<_>, _>>();
        let Ok(automation) = automation else {
            return false;
        };
        let environments = tags
            .iter()
            .filter_map(|tag| tag.strip_prefix(ENVIRONMENT_TAG))
            .map(|value| AcceptanceEnvironment::parse(value).ok_or(value))
            .collect::<Result<Vec<_>, _>>();
        let Ok(environments) = environments else {
            return false;
        };
        let platform_targets = tags
            .iter()
            .filter_map(|tag| tag.strip_prefix(TARGET_TAG))
            .map(|value| PlatformTarget::parse(value).ok_or(value))
            .collect::<Result<Vec<_>, _>>();
        let Ok(platform_targets) = platform_targets else {
            return false;
        };
        let platform_target_matches =
            match (self.target.platform_target, platform_targets.as_slice()) {
                (None, []) => true,
                (Some(expected), [actual]) => expected == *actual,
                _ => false,
            };
        matches!(
            (
                scenario_ids.as_slice(),
                automation.as_slice(),
                environments.as_slice()
            ),
            ([scenario_id], [automation], [environment])
                if self.scenario_ids.contains(scenario_id.as_str())
                    && *automation == self.target.automation
                    && *environment == self.target.environment
        ) && platform_target_matches
    }
}

pub fn required_runner_capabilities(
    metadata: &[ScenarioMetadata],
    partition: &ExecutionPartition,
) -> Result<Vec<RunnerCapability>, String> {
    if !partition.target.is_automated() {
        return Err("manual execution has no automated runner capability policy".to_owned());
    }
    let mut required = BTreeSet::new();
    for scenario in metadata.iter().filter(|scenario| {
        partition
            .scenario_ids
            .contains(scenario.scenario_id.as_str())
    }) {
        if !partition.target.matches(scenario) {
            return Err(format!(
                "scenario `{}` does not match execution target {}",
                scenario.scenario_id, partition.target
            ));
        }
        required.extend(scenario.capabilities.iter().copied());
    }
    Ok(required
        .into_iter()
        .map(runner_capability)
        .collect::<Vec<_>>())
}

pub(crate) fn runner_capability(capability: ScenarioCapability) -> RunnerCapability {
    let environment_variable = match capability {
        ScenarioCapability::Gpu => GPU_CAPABILITY_ENV,
        ScenarioCapability::UnixEditorHost => UNIX_EDITOR_HOST_CAPABILITY_ENV,
        ScenarioCapability::CompleteDescendantContainment => {
            COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV
        }
        ScenarioCapability::NativeFfi => NATIVE_FFI_CAPABILITY_ENV,
        ScenarioCapability::Dotnet => DOTNET_CAPABILITY_ENV,
        ScenarioCapability::Nativeaot => NATIVEAOT_CAPABILITY_ENV,
        ScenarioCapability::AndroidToolchain => ANDROID_TOOLCHAIN_CAPABILITY_ENV,
        ScenarioCapability::WebToolchain => WEB_TOOLCHAIN_CAPABILITY_ENV,
        ScenarioCapability::BareToolchain => BARE_TOOLCHAIN_CAPABILITY_ENV,
        ScenarioCapability::TargetDevice => TARGET_DEVICE_CAPABILITY_ENV,
    };
    RunnerCapability {
        capability,
        environment_variable,
        required_value: "1",
    }
}

pub(super) fn validate_automation_oracle(
    automation: AutomationMode,
    oracle_class: OracleClass,
    independence: OracleIndependence,
    location: &str,
    violations: &mut Vec<String>,
) {
    let human_oracle = oracle_class == OracleClass::HumanReview
        && independence == OracleIndependence::IndependentHumanJudgment;
    if automation == AutomationMode::Manual && !human_oracle {
        violations.push(format!(
            "{location}: manual automation requires `@oracle:human-review` and \
             `@independence:independent-human-judgment`"
        ));
    } else if automation == AutomationMode::Automated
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
