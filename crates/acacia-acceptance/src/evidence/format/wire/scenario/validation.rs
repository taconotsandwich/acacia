use std::collections::BTreeSet;

use crate::CapabilityPreflightStatus;

use super::{
    super::{
        capability::WireCapabilityDecision,
        control::{WireMutationOutcome, WireNegativeControl},
        failure::WireScenarioFailure,
        fixture::{WireArtifact, WireFixture},
        observation::{
            validate_typed_observation_set, WireObservationVerdict, WireRawObservation,
            WireValidatedObservation,
        },
        scalar::{
            canonical_relative_path, WireAdapter, WireAutomationMode, WireCapability,
            WireDeclaredClock, WireDeclaredRandomness, WireReviewStatus, WireTarget,
        },
    },
    teardown::{WireTeardown, WireTeardownNotStartedReason},
    WireDeclaredControls, WireExecutionIdentity, WireInstalledAdapter, WireInstalledClock,
    WireInstalledRandomness, WireScenarioAuthority, WireScenarioBody, WireScenarioExecution,
    WireScenarioMetadata, WireScenarioOutcome, WireScenarioSkip,
};

mod authority;
mod correlation;
mod platform;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) fn recomputed_authority_digest(
    metadata: &WireScenarioMetadata,
    controls: &WireDeclaredControls,
    authority: &WireScenarioAuthority,
) -> acacia_validation::EvidenceDigest {
    authority::expected_digest(metadata, controls, authority)
}

pub(super) fn validate_body(value: &WireScenarioBody, target: &WireTarget) -> Result<(), String> {
    value.metadata.execution.validate()?;
    validate_metadata(value, target)?;
    if let Some(fixture) = &value.fixture {
        fixture.validate()?;
    } else if value.execution.outcome != WireScenarioOutcome::Disputed {
        return Err("non-disputed scenario has no explicit fixture binding".to_owned());
    }
    value.declared_controls.clock.validate()?;
    validate_unique(&value.declared_controls.adapters, "declared adapters")?;
    validate_unique(
        &value.declared_controls.capabilities,
        "declared capabilities",
    )?;
    platform::validate_declared_adapter_inventory(
        &value.declared_controls.adapters,
        target.automation,
        value.execution.outcome,
    )?;
    platform::validate_platform_binding(
        &value.declared_controls.adapters,
        &value.declared_controls.capabilities,
        target,
    )?;
    authority::validate(value)?;
    value.execution.duration.validate()?;
    value.execution.teardown.validate()?;
    validate_installed_adapters(&value.execution.installed_adapters)?;
    platform::validate_capabilities(&value.execution.capability_decisions, target)?;
    validate_raw_observations(&value.execution.raw_observations)?;
    validate_artifacts(&value.execution.artifacts)?;
    validate_validated_observations(
        &value.execution.validated_observations,
        &value.execution.artifacts,
    )?;
    validate_failures(&value.execution.failures)?;
    validate_skips(&value.execution.skips)?;
    validate_controls(
        &value.execution.negative_controls,
        &value.metadata.execution,
        &value.authority,
    )?;
    validate_capability_inventory(value)?;
    correlation::validate(value)?;
    validate_terminal(value)?;
    validate_observation_pairing(
        &value.execution.raw_observations,
        &value.execution.validated_observations,
        value.execution.outcome,
        &value.execution.failures,
    )
}

fn validate_metadata(value: &WireScenarioBody, target: &WireTarget) -> Result<(), String> {
    let metadata = &value.metadata;
    if metadata.source_line == 0 {
        return Err("scenario source line must be positive".to_owned());
    }
    require_canonical_text(&metadata.feature, "feature name")?;
    require_canonical_text(&metadata.scenario, "scenario name")?;
    let ordinary = metadata.execution.case_id.is_none();
    if ordinary != metadata.case_row_ordinal.is_none() {
        return Err("scenario case ID and row ordinal must be present together".to_owned());
    }
    if metadata.case_row_ordinal == Some(0) {
        return Err("scenario case row ordinal must be positive".to_owned());
    }
    if metadata.automation != target.automation
        || metadata.environment != target.environment
        || metadata.platform_target != target.platform_target
    {
        return Err("scenario execution target differs from its subject".to_owned());
    }
    let path = std::path::Path::new(&metadata.reviewed_source_path);
    let canonical = canonical_relative_path(path, "reviewed scenario source")
        .map_err(|error| error.to_string())?;
    if canonical != metadata.reviewed_source_path {
        return Err("reviewed source path is not canonical".to_owned());
    }
    if value.authority.oracle_observation_ids.is_empty() {
        return Err("scenario authority has no typed oracle observation IDs".to_owned());
    }
    validate_unique(
        &value.authority.oracle_observation_ids,
        "oracle observation IDs",
    )?;
    for id in &value.authority.oracle_observation_ids {
        crate::ObservationId::parse(id)
            .map_err(|error| format!("invalid oracle observation ID: {error}"))?;
    }
    validate_unique(
        &value.authority.negative_control_ids,
        "declared negative controls",
    )
}

fn validate_terminal(value: &WireScenarioBody) -> Result<(), String> {
    let execution = &value.execution;
    match execution.outcome {
        WireScenarioOutcome::Passed => {
            require_approved(&value.authority)?;
            require_completed_attempt(execution)?;
            require_all_capabilities_available(execution)?;
            if !execution.failures.is_empty()
                || !execution.skips.is_empty()
                || !execution.teardown.is_completed_success()
            {
                return Err("passed scenario carries red or skipped terminal evidence".to_owned());
            }
            require_exact_passed_observations(
                &value.authority.oracle_observation_ids,
                &execution.validated_observations,
            )?;
            require_exact_passed_controls(value)?;
            require_installed_controls(value)?;
        }
        WireScenarioOutcome::Skipped => {
            require_approved(&value.authority)?;
            require_completed_attempt(execution)?;
            require_all_capabilities_available(execution)?;
            if execution.skips.is_empty()
                || !execution.failures.is_empty()
                || !execution.teardown.is_completed_success()
            {
                return Err("skipped scenario has inconsistent terminal evidence".to_owned());
            }
            require_no_red_observations(&execution.validated_observations, "skipped scenario")?;
            require_caught_controls(&execution.negative_controls, "skipped scenario")?;
            require_installed_controls(value)?;
        }
        WireScenarioOutcome::Unavailable => {
            require_approved(&value.authority)?;
            require_not_started_empty(execution)?;
            if !matches!(
                &execution.teardown,
                WireTeardown::NotStarted {
                    reason: WireTeardownNotStartedReason::CapabilityUnavailable,
                    ..
                }
            ) || !has_capability_status(execution, CapabilityPreflightStatus::Unavailable)
                || has_capability_status(execution, CapabilityPreflightStatus::Failed)
            {
                return Err("unavailable scenario lacks unavailable capability evidence".to_owned());
            }
        }
        WireScenarioOutcome::Disputed => {
            if value.authority.review_status != WireReviewStatus::Disputed {
                return Err("disputed outcome requires disputed review status".to_owned());
            }
            require_not_started_empty(execution)?;
            if !matches!(
                &execution.teardown,
                WireTeardown::NotStarted {
                    reason: WireTeardownNotStartedReason::Disputed,
                    ..
                }
            ) || !execution.capability_decisions.is_empty()
            {
                return Err("disputed scenario carries execution evidence".to_owned());
            }
        }
        WireScenarioOutcome::Failed => {
            require_approved(&value.authority)?;
            validate_failed_terminal(execution)?;
        }
    }
    Ok(())
}

fn require_exact_passed_observations(
    oracle_observation_ids: &[String],
    observations: &[WireValidatedObservation],
) -> Result<(), String> {
    require_no_red_observations(observations, "passed scenario")?;
    for oracle_id in oracle_observation_ids {
        let matching = observations
            .iter()
            .filter(|observation| observation.contract.observation_id == *oracle_id)
            .collect::<Vec<_>>();
        let [observation] = matching.as_slice() else {
            return Err(format!(
                "passed scenario does not carry oracle observation `{oracle_id}` exactly once"
            ));
        };
        if observation.verdict != WireObservationVerdict::Match {
            return Err(format!(
                "passed scenario oracle observation `{oracle_id}` is not a match"
            ));
        }
    }
    Ok(())
}

fn require_no_red_observations(
    observations: &[WireValidatedObservation],
    terminal: &str,
) -> Result<(), String> {
    if observations
        .iter()
        .any(|observation| observation.verdict == WireObservationVerdict::Mismatch)
    {
        Err(format!(
            "{terminal} carries a mismatching typed observation"
        ))
    } else {
        Ok(())
    }
}

fn require_caught_controls(controls: &[WireNegativeControl], terminal: &str) -> Result<(), String> {
    require_caught_control_outcomes(
        controls.iter().map(|control| control.mutation.outcome),
        terminal,
    )
}

fn require_caught_control_outcomes(
    outcomes: impl IntoIterator<Item = WireMutationOutcome>,
    terminal: &str,
) -> Result<(), String> {
    if outcomes
        .into_iter()
        .any(|outcome| outcome != WireMutationOutcome::Caught)
    {
        Err(format!("{terminal} carries an uncaught negative control"))
    } else {
        Ok(())
    }
}

fn validate_failed_terminal(execution: &WireScenarioExecution) -> Result<(), String> {
    match &execution.teardown {
        WireTeardown::Completed { .. } => {
            require_completed_attempt(execution)?;
            require_all_capabilities_available(execution)?;
            if execution.failures.is_empty() && !execution.teardown.has_completed_failure() {
                return Err("failed scenario carries no structured red evidence".to_owned());
            }
        }
        WireTeardown::NotStarted { reason, .. } => {
            require_failed_not_started_shape(execution)?;
            match reason {
                WireTeardownNotStartedReason::CapabilityFailed => {
                    if !has_capability_status(execution, CapabilityPreflightStatus::Failed) {
                        return Err(
                            "capability-failed scenario has no failed capability decision"
                                .to_owned(),
                        );
                    }
                }
                WireTeardownNotStartedReason::HarnessFailed => {
                    require_all_capabilities_available(execution)?;
                    if !execution.failures.iter().any(|failure| {
                        matches!(failure, WireScenarioFailure::HarnessContract { .. })
                    }) {
                        return Err(
                            "harness-failed scenario has no harness-contract failure".to_owned()
                        );
                    }
                }
                WireTeardownNotStartedReason::CapabilityUnavailable
                | WireTeardownNotStartedReason::Disputed
                | WireTeardownNotStartedReason::Manual => {
                    return Err("failed scenario has an incompatible not-started reason".to_owned());
                }
            }
        }
    }
    Ok(())
}

fn require_all_capabilities_available(execution: &WireScenarioExecution) -> Result<(), String> {
    if execution
        .capability_decisions
        .iter()
        .all(|decision| decision.status() == CapabilityPreflightStatus::Available)
    {
        Ok(())
    } else {
        Err("started scenario carries a non-available capability decision".to_owned())
    }
}

fn has_capability_status(
    execution: &WireScenarioExecution,
    status: CapabilityPreflightStatus,
) -> bool {
    execution
        .capability_decisions
        .iter()
        .any(|decision| decision.status() == status)
}

fn validate_capability_inventory(value: &WireScenarioBody) -> Result<(), String> {
    if value.execution.outcome == WireScenarioOutcome::Disputed {
        return Ok(());
    }
    let observed = value
        .execution
        .capability_decisions
        .iter()
        .map(|decision| decision.capability)
        .collect::<Vec<_>>();
    if observed != value.declared_controls.capabilities {
        return Err("capability decisions differ from the declared capability set".to_owned());
    }
    if let WireTeardown::NotStarted {
        capability_decisions,
        ..
    } = &value.execution.teardown
    {
        if capability_decisions != &value.execution.capability_decisions {
            return Err("teardown and scenario capability decisions differ".to_owned());
        }
    }
    Ok(())
}

fn require_approved(authority: &WireScenarioAuthority) -> Result<(), String> {
    if authority.review_status == WireReviewStatus::Approved {
        Ok(())
    } else {
        Err("non-disputed outcome requires approved review status".to_owned())
    }
}

fn require_completed_attempt(execution: &WireScenarioExecution) -> Result<(), String> {
    if execution.attempt != 1 || !matches!(&execution.teardown, WireTeardown::Completed { .. }) {
        Err("completed scenario must record attempt one and completed teardown".to_owned())
    } else {
        Ok(())
    }
}

fn require_not_started_empty(execution: &WireScenarioExecution) -> Result<(), String> {
    if execution.attempt != 0
        || !execution.duration.is_zero()
        || !execution.installed_adapters.is_empty()
        || !execution.raw_observations.is_empty()
        || !execution.validated_observations.is_empty()
        || !execution.artifacts.is_empty()
        || !execution.negative_controls.is_empty()
        || !execution.failures.is_empty()
        || !execution.skips.is_empty()
    {
        Err("not-started scenario carries runtime evidence".to_owned())
    } else {
        Ok(())
    }
}

fn require_failed_not_started_shape(execution: &WireScenarioExecution) -> Result<(), String> {
    if execution.attempt != 0
        || !execution.duration.is_zero()
        || !execution.installed_adapters.is_empty()
        || !execution.raw_observations.is_empty()
        || !execution.validated_observations.is_empty()
        || !execution.artifacts.is_empty()
        || !execution.negative_controls.is_empty()
        || !execution.skips.is_empty()
    {
        return Err("not-started failed scenario carries runtime evidence".to_owned());
    }
    Ok(())
}

fn require_exact_passed_controls(value: &WireScenarioBody) -> Result<(), String> {
    let actual = value
        .execution
        .negative_controls
        .iter()
        .map(|control| &control.control_id)
        .collect::<Vec<_>>();
    let expected = value
        .authority
        .negative_control_ids
        .iter()
        .collect::<Vec<_>>();
    if actual != expected {
        return Err("passed scenario lacks its exact caught negative-control inventory".to_owned());
    }
    require_caught_controls(&value.execution.negative_controls, "passed scenario")
}

fn require_installed_controls(value: &WireScenarioBody) -> Result<(), String> {
    let installed_adapters = value
        .execution
        .installed_adapters
        .iter()
        .map(|report| report.adapter)
        .collect::<Vec<_>>();
    if installed_adapters != value.declared_controls.adapters {
        return Err("installed adapter inventory differs from the declared set".to_owned());
    }
    let clock_matches =
        match value.declared_controls.clock {
            WireDeclaredClock::None => value
                .execution
                .installed_adapters
                .iter()
                .all(|report| report.clock == WireInstalledClock::None),
            WireDeclaredClock::Wall => {
                value.execution.installed_adapters.iter().all(|report| {
                    matches!(
                        report.clock,
                        WireInstalledClock::None | WireInstalledClock::Wall
                    )
                }) && value
                    .execution
                    .installed_adapters
                    .iter()
                    .any(|report| report.clock == WireInstalledClock::Wall)
            }
            WireDeclaredClock::Fixed {
                numerator,
                denominator,
            } => {
                let seconds_bits = ((numerator as f64 / denominator as f64) as f32).to_bits();
                value.execution.installed_adapters.iter().all(|report| {
                    matches!(report.clock, WireInstalledClock::None)
                        || report.clock == (WireInstalledClock::FixedSeconds { seconds_bits })
                }) && value.execution.installed_adapters.iter().any(|report| {
                    report.clock == (WireInstalledClock::FixedSeconds { seconds_bits })
                })
            }
        };
    let randomness_matches = match value.declared_controls.randomness {
        WireDeclaredRandomness::None => value
            .execution
            .installed_adapters
            .iter()
            .all(|report| report.randomness == WireInstalledRandomness::None),
        WireDeclaredRandomness::Seed(seed) => {
            value.execution.installed_adapters.iter().all(|report| {
                report.randomness == WireInstalledRandomness::None
                    || report.randomness == WireInstalledRandomness::Seed(seed)
            }) && value
                .execution
                .installed_adapters
                .iter()
                .any(|report| report.randomness == WireInstalledRandomness::Seed(seed))
        }
    };
    if !clock_matches || !randomness_matches {
        return Err("installed controls differ from the declared controls".to_owned());
    }
    Ok(())
}

fn validate_installed_adapters(values: &[WireInstalledAdapter]) -> Result<(), String> {
    validate_unique_by(
        values,
        |left, right| left.adapter < right.adapter,
        "installed adapters",
    )
}

fn validate_raw_observations(values: &[WireRawObservation]) -> Result<(), String> {
    for value in values {
        value.validate()?;
    }
    Ok(())
}

fn validate_validated_observations(
    values: &[WireValidatedObservation],
    artifacts: &[WireArtifact],
) -> Result<(), String> {
    validate_typed_observation_set(values, artifacts)
}

fn validate_artifacts(values: &[WireArtifact]) -> Result<(), String> {
    let mut logical_paths = BTreeSet::new();
    for value in values {
        value.validate()?;
        if !logical_paths.insert(value.logical_path.as_str()) {
            return Err("artifact logical paths must be unique within a scenario".to_owned());
        }
    }
    validate_unique_by(
        values,
        |left, right| left.artifact_id < right.artifact_id,
        "artifacts",
    )
}

fn validate_failures(values: &[WireScenarioFailure]) -> Result<(), String> {
    for value in values {
        value.validate()?;
    }
    Ok(())
}

fn validate_skips(values: &[WireScenarioSkip]) -> Result<(), String> {
    let mut identities = BTreeSet::new();
    for value in values {
        if value.source_line == 0 {
            return Err("skipped step source line must be positive".to_owned());
        }
        require_canonical_text(&value.text, "skipped step text")?;
        require_canonical_text(&value.reason, "skipped step reason")?;
        let identity = (
            value.phase,
            value.step_kind,
            value.source_line,
            value.text.as_str(),
        );
        if !identities.insert(identity) {
            return Err("duplicate skipped-step identity".to_owned());
        }
    }
    Ok(())
}

fn validate_controls(
    values: &[WireNegativeControl],
    execution: &WireExecutionIdentity,
    authority: &WireScenarioAuthority,
) -> Result<(), String> {
    for value in values {
        value.validate(
            execution,
            &authority.authority_digest,
            &authority.policy_digest,
        )?;
        if value.oracle_id != authority.oracle_id {
            return Err("negative-control oracle differs from scenario authority".to_owned());
        }
    }
    validate_unique_by(
        values,
        |left, right| left.control_id < right.control_id,
        "negative controls",
    )
}

fn validate_observation_pairing(
    raw: &[WireRawObservation],
    validated: &[WireValidatedObservation],
    outcome: WireScenarioOutcome,
    failures: &[WireScenarioFailure],
) -> Result<(), String> {
    if validated.is_empty() {
        let has_observation_failure = failures
            .iter()
            .any(|failure| matches!(failure, WireScenarioFailure::ObservationSet { .. }));
        if !raw.is_empty() && (outcome != WireScenarioOutcome::Failed || !has_observation_failure) {
            return Err("raw observations have no validated typed result".to_owned());
        }
        return Ok(());
    }
    if raw.len() != validated.len() {
        return Err("raw and validated observation inventories differ".to_owned());
    }
    for observation in validated {
        let matching = raw
            .iter()
            .filter(|raw| raw.observation_id == observation.contract.observation_id)
            .collect::<Vec<_>>();
        let [raw_value] = matching.as_slice() else {
            return Err("validated observation lacks exactly one matching raw value".to_owned());
        };
        observation.validate_verdict(raw_value, raw)?;
    }
    Ok(())
}

fn validate_unique<T: Ord>(values: &[T], field: &str) -> Result<(), String> {
    if values.windows(2).all(|pair| pair[0] < pair[1]) {
        Ok(())
    } else {
        Err(format!("{field} must be strictly ordered and unique"))
    }
}

fn validate_unique_by<T>(
    values: &[T],
    is_strictly_ordered: impl Fn(&T, &T) -> bool,
    field: &str,
) -> Result<(), String> {
    if values
        .windows(2)
        .all(|pair| is_strictly_ordered(&pair[0], &pair[1]))
    {
        Ok(())
    } else {
        Err(format!("{field} must be strictly ordered and unique"))
    }
}

fn require_canonical_text(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        Err(format!("{field} must be trimmed single-line text"))
    } else {
        Ok(())
    }
}
