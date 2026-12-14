mod capability_plan;
#[cfg(test)]
#[path = "tests/host_probe/capability_plan_tests/mod.rs"]
mod capability_plan_tests;
mod execution_identity;
mod metadata;
mod preflight;
mod probes;

use std::{collections::BTreeSet, fmt};

pub use capability_plan::{CapabilityExecutionDecision, CapabilityExecutionPlan, plan_runner_capability_environment};
pub use execution_identity::{
    ScenarioCaseId, ScenarioCaseMetadata, ScenarioExecutionId, ScenarioId, runtime_scenario_execution_id,
};
pub use metadata::{
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget, RandomnessControl,
    ScenarioAdapter, ScenarioCapability, ScenarioMetadata, load_features, parse_feature_metadata,
};
#[cfg(test)]
pub(crate) use preflight::preflight_runner_capability_values;
pub(crate) use preflight::{
    AndroidNdkExecutableIdentities, AndroidToolchainOwner, BareToolchainOwner, TargetDeviceOwner, WebToolchainOwner,
};
pub use preflight::{
    COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID, CapabilityPreflightError, CapabilityPreflightOutcome,
    CapabilityPreflightReason, CapabilityPreflightStatus, CapabilityPreflightSummary, CapabilityProbeFacts,
    CapabilityProbeLease, CapabilityProbeRegistry, CompleteDescendantContainmentFacts, ProcessContainmentBackend,
    preflight_runner_capability_environment, validate_runner_capability_declaration_environment,
    validate_runner_capability_environment,
};
pub use probes::{HostCapabilityProbeCollectionError, collect_host_capability_probes};

const AUTOMATION_TAG: &str = "automation:";
const ENVIRONMENT_TAG: &str = "environment:";
const TARGET_TAG: &str = "target:";

pub const GPU_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_GPU";
pub const UNIX_EDITOR_HOST_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_UNIX_EDITOR_HOST";
pub const COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV: &str = "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT";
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
    pub const fn from_metadata(metadata: &ScenarioMetadata) -> Self {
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

    #[must_use]
    pub fn matches_tags(self, tags: &[String]) -> bool {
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
        let platform_target_matches = match (self.platform_target, platform_targets.as_slice()) {
            (None, []) => true,
            (Some(expected), [actual]) => expected == *actual,
            _ => false,
        };
        matches!(
            (automation.as_slice(), environments.as_slice()),
            ([automation], [environment])
                if *automation == self.automation && *environment == self.environment
        ) && platform_target_matches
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

pub fn required_runner_capabilities(
    metadata: &[ScenarioMetadata],
    target: ExecutionTarget,
) -> Result<Vec<RunnerCapability>, String> {
    if !target.is_automated() {
        return Err("manual execution has no automated runner capability policy".to_owned());
    }
    let mut required = BTreeSet::new();
    for scenario in metadata.iter().filter(|scenario| target.matches(scenario)) {
        required.extend(scenario.capabilities.iter().copied());
    }
    Ok(required.into_iter().map(runner_capability).collect::<Vec<_>>())
}

pub(crate) fn runner_capability(capability: ScenarioCapability) -> RunnerCapability {
    let environment_variable = match capability {
        ScenarioCapability::Gpu => GPU_CAPABILITY_ENV,
        ScenarioCapability::UnixEditorHost => UNIX_EDITOR_HOST_CAPABILITY_ENV,
        ScenarioCapability::CompleteDescendantContainment => COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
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
