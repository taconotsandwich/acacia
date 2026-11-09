mod catalog;
mod execution;
mod execution_identity;
mod metadata;
mod schema;
mod steps;

use std::{fmt, path::Path};

use cucumber::{
    feature::Ext as _,
    gherkin::{Feature, Step},
    step::Collection,
};

use crate::feature_identity::FeatureCorpusSnapshot;

#[cfg(test)]
pub(crate) use catalog::ScenarioNegativeControlBinding;
#[cfg(test)]
pub(crate) use catalog::TestAuthorityScenario;
pub use catalog::{
    FixtureLayout, ReviewedFeatureCorpus, ReviewedFeatureExecution, ScenarioCatalog,
    ScenarioCatalogEntry, ScenarioInputAuthority, ScenarioReviewStatus,
    checked_in_scenario_catalog,
};
pub(crate) use catalog::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy};
#[cfg(test)]
pub(crate) use execution::preflight_runner_capability_values;
pub(crate) use execution::runner_capability;
pub use execution::{
    ANDROID_DEVICE_ID_ENV, ANDROID_TOOLCHAIN_CAPABILITY_ENV, BARE_TOOLCHAIN_CAPABILITY_ENV,
    COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV, COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    CapabilityExecutionDecision, CapabilityExecutionPlan, CapabilityPreflightError,
    CapabilityPreflightOutcome, CapabilityPreflightReason, CapabilityPreflightStatus,
    CapabilityPreflightSummary, CapabilityProbeFacts, CapabilityProbeLease,
    CapabilityProbeRegistry, CompleteDescendantContainmentFacts, DOTNET_CAPABILITY_ENV,
    ExecutionPartition, ExecutionTarget, GPU_CAPABILITY_ENV, HostCapabilityProbeCollectionError,
    IOS_DEVICE_ID_ENV, NATIVE_FFI_CAPABILITY_ENV, NATIVEAOT_CAPABILITY_ENV,
    ProcessContainmentBackend, RunnerCapability, TARGET_DEVICE_CAPABILITY_ENV,
    TARGET_DEVICE_RUNNER_PATH_ENV, UNIX_EDITOR_HOST_CAPABILITY_ENV, WEB_TOOLCHAIN_CAPABILITY_ENV,
    WINDOWS_DEVICE_ID_ENV, collect_host_capability_probes, plan_runner_capability_environment,
    preflight_runner_capability_environment, required_runner_capabilities,
    validate_runner_capability_declaration_environment, validate_runner_capability_environment,
};
#[cfg(test)]
pub(crate) use execution::{AndroidToolchainOwner, TargetDeviceOwner, WebToolchainOwner};
pub use execution_identity::{
    ScenarioCaseId, ScenarioCaseMetadata, ScenarioExecutionId, runtime_scenario_execution_id,
};
pub use metadata::{
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget,
    RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioMetadata,
};
pub(crate) use metadata::{criticality_tag, independence_tag, platform_binding_violations};
pub(crate) use schema::is_known_tag;

/// All violations found in one feature-suite preflight.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureContractError {
    violations: Vec<String>,
}

impl FeatureContractError {
    fn new(violations: Vec<String>) -> Self {
        Self { violations }
    }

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
    FeatureCorpusSnapshot::capture(path).map(FeatureCorpusSnapshot::into_features)
}

pub(crate) fn validate_feature_schema(
    features: &[Feature],
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    schema::validate_feature_schema(features)
}

pub(crate) fn validate_feature_metadata_against_catalog(
    features: &[Feature],
    catalog: &ScenarioCatalog,
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    let metadata = validate_feature_schema(features)?;
    let violations = catalog.validate_subset(&metadata);
    if violations.is_empty() {
        Ok(metadata)
    } else {
        Err(FeatureContractError::new(violations))
    }
}

/// Validate scenario-local schema and bind it to the checked-in scenario catalog.
pub fn validate_feature_metadata(
    features: &[Feature],
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    validate_feature_metadata_against_catalog(features, checked_in_scenario_catalog())
}

/// Require the loaded feature inventory to exactly cover the checked-in scenario catalog.
pub fn validate_feature_catalog(
    features: &[Feature],
) -> Result<Vec<ScenarioMetadata>, FeatureContractError> {
    let metadata = validate_feature_metadata(features)?;
    let violations = checked_in_scenario_catalog().validate_complete(&metadata);
    if violations.is_empty() {
        Ok(metadata)
    } else {
        Err(FeatureContractError::new(violations))
    }
}

pub fn review_feature_corpus(
    repository_root: &Path,
    snapshot: FeatureCorpusSnapshot,
) -> Result<ReviewedFeatureCorpus, FeatureContractError> {
    checked_in_scenario_catalog()
        .review(repository_root, snapshot)
        .map_err(|violation| FeatureContractError::new(vec![violation]))
}

/// Require every authored step to resolve to exactly one registered step.
pub fn validate_step_definitions<World>(
    features: &[Feature],
    collection: &Collection<World>,
) -> Result<(), FeatureContractError> {
    let mut violations = Vec::new();
    for feature in features {
        let feature = match expand_feature_examples(feature) {
            Ok(feature) => feature,
            Err(violation) => {
                violations.push(violation);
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
    let metadata_result = validate_feature_catalog(features);
    let step_result = validate_step_definitions(features, collection);
    match (metadata_result, step_result) {
        (Ok(metadata), Ok(())) => Ok(metadata),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(mut metadata_error), Err(step_error)) => {
            for violation in step_error.violations {
                if !metadata_error.violations.contains(&violation) {
                    metadata_error.violations.push(violation);
                }
            }
            Err(metadata_error)
        }
    }
}

fn expand_feature_examples(feature: &Feature) -> Result<Feature, String> {
    feature.clone().expand_examples().map_err(|error| {
        format!(
            "{}: scenario examples cannot be expanded: {error}",
            feature_location(feature)
        )
    })
}

fn feature_location(feature: &Feature) -> String {
    feature.path.as_deref().map_or_else(
        || format!("<memory>:{}", feature.position.line),
        |path| format!("{}:{}", path.display(), feature.position.line),
    )
}

#[cfg(test)]
#[path = "tests/contract/binding_tests/mod.rs"]
mod binding_tests;
#[cfg(test)]
#[path = "tests/contract/execution_identity_tests/mod.rs"]
mod execution_identity_tests;
#[cfg(test)]
#[path = "tests/contract/outline_tests/mod.rs"]
mod outline_tests;
#[cfg(test)]
#[path = "tests/contract/schema_tests/mod.rs"]
mod schema_tests;
#[cfg(test)]
#[path = "tests/contract/mod.rs"]
mod tests;
