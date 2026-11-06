use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    EvidenceArtifact, EvidenceBundle, EvidenceMapping, EvidenceSubject, MutationEvidence,
    MutationOutcome, MutationSource, RunIdentity, TargetCardinality, ValidationOutcome,
};

use crate::{
    FixtureIdentity, ObservationContract, ObservationRequirement, ObservationVerdict,
    ReviewedFeatureCorpus, ScenarioExecutionId, ScenarioMetadata, ScenarioOutcome,
    contract::ScenarioEvidencePolicy,
    evidence::{
        AutomatedQualificationProjection, QualificationMutationSource,
        QualificationNegativeControl, QualificationObservationContract, QualificationScenario,
    },
};

use super::{AcceptanceQualificationError, invalid_input};

mod manual;
pub(super) use manual::evidence_from_manual_projection;

pub(super) struct EvidenceArtifactTemplate<'a> {
    pub(super) locator: &'a str,
    pub(super) media_type: &'a str,
    pub(super) content: &'a [u8],
    pub(super) append_scenario_locator: bool,
}

pub(super) fn evidence_from_automated_projection(
    reviewed: &ReviewedFeatureCorpus,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    projection: &AutomatedQualificationProjection,
    run: RunIdentity,
    artifact_template: EvidenceArtifactTemplate<'_>,
) -> Result<EvidenceBundle, AcceptanceQualificationError> {
    let reported = projected_by_execution_id(projection)?;
    require_exact_projected_inventory(metadata, &reported)?;
    let mut mappings = Vec::with_capacity(metadata.len());
    for scenario in metadata {
        let fixture = fixtures.get(scenario.scenario_id.as_str());
        let execution_ids = scenario.execution_ids();
        let rows = execution_ids
            .iter()
            .map(|execution_id| {
                reported
                    .get(execution_id)
                    .copied()
                    .expect("exact execution inventory was checked")
            })
            .collect::<Vec<_>>();
        for row in &rows {
            validate_projected_scenario(reviewed, scenario, fixture, row, projection)?;
        }
        let policy = reviewed
            .catalog()
            .audit_evidence_policy(&scenario.scenario_id)
            .ok_or_else(|| {
                invalid_input(format!(
                    "scenario `{}` has no declared closed-catalog evidence policy",
                    scenario.scenario_id
                ))
            })?;
        let observed_targets = execution_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let targets = TargetCardinality::new(
            format!("acceptance scenario {}", scenario.scenario_id),
            execution_ids.len(),
            observed_targets,
        )?;
        let artifact = evidence_artifact(&artifact_template, &format!("{}", scenario.scenario_id))?;
        let subject = EvidenceSubject::new(
            policy.evidence_id().clone(),
            scenario.requirement_id.clone(),
            policy.oracle_id().clone(),
            scenario.environment.as_str(),
        )?;
        let mut mapping = EvidenceMapping::new(
            &run,
            subject,
            aggregate_projected_outcomes(&rows),
            artifact,
            targets.clone(),
        )?;
        for binding in policy.negative_control_bindings() {
            let control_id = &binding.negative_control().id;
            let outcomes = rows
                .iter()
                .map(|row| {
                    row.execution
                        .negative_controls
                        .iter()
                        .find(|control| &control.control_id == control_id)
                        .map(|control| control.mutation.outcome)
                })
                .collect::<Vec<_>>();
            let Some(control_outcome) = aggregate_complete_control_outcomes(&outcomes) else {
                continue;
            };
            let mutation = MutationEvidence::new(
                binding.negative_control().mutation_id.clone(),
                policy
                    .negative_control_source(control_id)
                    .expect("the reviewed binding was resolved above"),
                mapping.observation_digest().clone(),
                control_outcome,
            )
            .map_err(|error| invalid_input(error.to_string()))?;
            mapping = mapping.with_negative_control(
                &run,
                control_id.clone(),
                mutation,
                evidence_artifact(
                    &artifact_template,
                    &format!("{}:negative-control:{control_id}", scenario.scenario_id),
                )?,
                targets.clone(),
            )?;
        }
        mappings.push(mapping);
    }
    Ok(EvidenceBundle::new(run, mappings)?)
}

pub(super) fn aggregate_complete_control_outcomes(
    outcomes: &[Option<MutationOutcome>],
) -> Option<MutationOutcome> {
    if outcomes.is_empty() || outcomes.iter().any(Option::is_none) {
        return None;
    }
    for outcome in [
        MutationOutcome::Survived,
        MutationOutcome::Unviable,
        MutationOutcome::Timeout,
    ] {
        if outcomes.contains(&Some(outcome)) {
            return Some(outcome);
        }
    }
    Some(MutationOutcome::Caught)
}

fn projected_by_execution_id(
    projection: &AutomatedQualificationProjection,
) -> Result<BTreeMap<ScenarioExecutionId, &QualificationScenario>, AcceptanceQualificationError> {
    let mut reported = BTreeMap::new();
    for scenario in &projection.scenarios {
        let execution_id = scenario.metadata.execution_id.clone();
        if reported.insert(execution_id.clone(), scenario).is_some() {
            return Err(invalid_input(format!(
                "canonical evidence repeats execution identity `{execution_id}`"
            )));
        }
    }
    Ok(reported)
}

fn require_exact_projected_inventory(
    metadata: &[ScenarioMetadata],
    reported: &BTreeMap<ScenarioExecutionId, &QualificationScenario>,
) -> Result<(), AcceptanceQualificationError> {
    let mut expected = BTreeSet::new();
    for execution_id in metadata.iter().flat_map(ScenarioMetadata::execution_ids) {
        if !expected.insert(execution_id.clone()) {
            return Err(invalid_input(format!(
                "validated metadata repeats execution identity `{execution_id}`"
            )));
        }
    }
    let actual = reported.keys().cloned().collect::<BTreeSet<_>>();
    if expected == actual {
        return Ok(());
    }
    let missing = expected
        .difference(&actual)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let unexpected = actual
        .difference(&expected)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    Err(invalid_input(format!(
        "canonical evidence execution inventory does not exactly match the reviewed target; \
         missing={missing:?}, unexpected={unexpected:?}"
    )))
}

fn validate_projected_scenario(
    reviewed: &ReviewedFeatureCorpus,
    expected: &ScenarioMetadata,
    expected_fixture: Option<&FixtureIdentity>,
    actual: &QualificationScenario,
    projection: &AutomatedQualificationProjection,
) -> Result<(), AcceptanceQualificationError> {
    let authority = reviewed
        .evidence_authority(&actual.metadata.execution_id)
        .map_err(invalid_input)?;
    let expected_row = expected_case_row_ordinal(expected, &actual.metadata.execution_id)?;
    let expected_path = authority.reviewed_source_path().to_str().ok_or_else(|| {
        invalid_input(format!(
            "reviewed source for `{}` is not UTF-8",
            actual.metadata.execution_id
        ))
    })?;
    let expected_target = crate::ExecutionTarget::from_metadata(expected);
    let metadata_matches = actual.metadata.case_row_ordinal == expected_row
        && actual.metadata.reviewed_source_path == expected_path
        && actual.metadata.source_line == expected.source_line as u64
        && actual.metadata.feature == expected.feature
        && actual.metadata.scenario == expected.scenario
        && actual.metadata.requirement_id == expected.requirement_id
        && actual.metadata.criticality == expected.criticality
        && actual.metadata.oracle_class == expected.oracle_class
        && actual.metadata.oracle_independence == expected.oracle_independence
        && actual.metadata.target == expected_target;
    if !metadata_matches {
        return Err(invalid_input(format!(
            "canonical metadata for `{}` differs from the reviewed feature corpus",
            actual.metadata.execution_id
        )));
    }
    let policy = authority.policy();
    let expected_oracle_ids = policy
        .oracle_observation_ids()
        .iter()
        .cloned()
        .collect::<Vec<_>>();
    let expected_control_ids = policy
        .negative_control_bindings()
        .iter()
        .map(|binding| binding.negative_control().id.clone())
        .collect::<Vec<_>>();
    let authority_matches = actual.authority.evidence_id == *policy.evidence_id()
        && actual.authority.oracle_id == *policy.oracle_id()
        && actual.authority.oracle_observation_ids == expected_oracle_ids
        && actual.authority.negative_control_ids == expected_control_ids
        && actual.authority.catalog_digest == *reviewed.catalog_digest()
        && actual.authority.policy_digest == policy.digest()
        && actual.authority.review_status == authority.review_status()
        && actual.authority.reviewed_source_digest == *authority.reviewed_source_digest()
        && actual.authority.feature_corpus_digest == *reviewed.digest()
        && actual.authority.fixture_inventory_digest == projection.subject.fixture_inventory_digest
        && actual.authority.authority_digest == *authority.digest();
    if !authority_matches {
        return Err(invalid_input(format!(
            "canonical authority for `{}` differs from the current reviewed authority",
            actual.metadata.execution_id
        )));
    }
    let declared_adapters = expected.adapters.iter().copied().collect::<Vec<_>>();
    let declared_capabilities = expected.capabilities.iter().copied().collect::<Vec<_>>();
    if actual.declared_controls.clock != expected.clock
        || actual.declared_controls.randomness != expected.randomness
        || actual.declared_controls.adapters != declared_adapters
        || actual.declared_controls.capabilities != declared_capabilities
    {
        return Err(invalid_input(format!(
            "canonical controls for `{}` differ from reviewed metadata",
            actual.metadata.execution_id
        )));
    }
    validate_fixture(&actual.metadata.execution_id, expected_fixture, actual)?;
    validate_execution_policy(policy, actual)
}

fn expected_case_row_ordinal(
    metadata: &ScenarioMetadata,
    execution_id: &ScenarioExecutionId,
) -> Result<Option<u64>, AcceptanceQualificationError> {
    let Some(case_id) = execution_id.case_id() else {
        return Ok(None);
    };
    metadata
        .cases
        .iter()
        .find(|case| case.case_id() == case_id)
        .map(|case| Some(case.row_ordinal() as u64))
        .ok_or_else(|| {
            invalid_input(format!(
                "execution identity `{execution_id}` has no reviewed Scenario Outline row"
            ))
        })
}

fn validate_fixture(
    execution_id: &ScenarioExecutionId,
    expected: Option<&FixtureIdentity>,
    actual: &QualificationScenario,
) -> Result<(), AcceptanceQualificationError> {
    match (expected, actual.fixture.as_ref()) {
        (None, None) => Ok(()),
        (Some(expected), Some(actual)) => {
            let files_match = actual.files.len() == expected.files.len()
                && actual
                    .files
                    .iter()
                    .zip(&expected.files)
                    .all(|(actual, expected)| {
                        actual.relative_path == expected.relative_path
                            && actual.permission_mode == expected.permission_mode
                            && actual.content.declared_length == expected.byte_length
                            && actual.content.digest == expected.content_digest
                            && actual.content.bytes == expected.contents
                    });
            if actual.name == expected.name
                && actual.source_kind == expected.source_kind
                && actual.source_digest == expected.content_digest
                && files_match
            {
                return Ok(());
            }
            Err(invalid_input(format!(
                "canonical fixture for `{execution_id}` differs from resolved fixture bytes"
            )))
        }
        _ => Err(invalid_input(format!(
            "canonical fixture binding for `{execution_id}` differs from the reviewed fixture \
             inventory"
        ))),
    }
}

fn validate_execution_policy(
    policy: &ScenarioEvidencePolicy,
    scenario: &QualificationScenario,
) -> Result<(), AcceptanceQualificationError> {
    for observation in &scenario.execution.raw_observations {
        let Some(contract) = policy
            .observation_contract()
            .contract(&observation.observation_id)
        else {
            return Err(foreign_observation(&scenario.metadata.execution_id));
        };
        if observation.unit != contract.unit() || observation.value.kind() != contract.value_kind()
        {
            return Err(foreign_observation(&scenario.metadata.execution_id));
        }
    }
    for observation in &scenario.execution.validated_observations {
        validate_current_contract(
            policy,
            &scenario.metadata.execution_id,
            &observation.contract,
        )?;
    }
    for installed in &scenario.execution.installed_adapters {
        if !scenario
            .declared_controls
            .adapters
            .contains(&installed.adapter)
        {
            return Err(invalid_input(format!(
                "canonical execution for `{}` installed undeclared adapter `{}`",
                scenario.metadata.execution_id,
                installed.adapter.as_str()
            )));
        }
    }
    for decision in &scenario.execution.capability_decisions {
        if !scenario
            .declared_controls
            .capabilities
            .contains(&decision.capability)
        {
            return Err(invalid_input(format!(
                "canonical execution for `{}` decided undeclared capability `{}`",
                scenario.metadata.execution_id,
                decision.capability.as_str()
            )));
        }
    }
    let expected_controls = policy
        .negative_control_bindings()
        .iter()
        .map(|binding| binding.negative_control().id.clone())
        .collect::<BTreeSet<_>>();
    let actual_controls = scenario
        .execution
        .negative_controls
        .iter()
        .map(|control| control.control_id.clone())
        .collect::<BTreeSet<_>>();
    if !actual_controls.is_subset(&expected_controls)
        || (scenario.execution.outcome == ScenarioOutcome::Passed
            && actual_controls != expected_controls)
    {
        return Err(invalid_input(format!(
            "canonical negative-control inventory for `{}` differs from current policy",
            scenario.metadata.execution_id
        )));
    }
    for control in &scenario.execution.negative_controls {
        validate_current_control(policy, scenario, control)?;
    }
    if scenario.execution.outcome == ScenarioOutcome::Passed {
        require_all_required_observations(policy, scenario)?;
    }
    if scenario.execution.outcome == ScenarioOutcome::Skipped
        && scenario
            .execution
            .validated_observations
            .iter()
            .any(|observation| observation.verdict == ObservationVerdict::Mismatch)
    {
        return Err(invalid_input(format!(
            "skipped canonical evidence for `{}` carries a mismatched observation",
            scenario.metadata.execution_id
        )));
    }
    Ok(())
}

fn require_all_required_observations(
    policy: &ScenarioEvidencePolicy,
    scenario: &QualificationScenario,
) -> Result<(), AcceptanceQualificationError> {
    for contract in policy.observation_contract().contracts() {
        if contract.requirement() != ObservationRequirement::Required {
            continue;
        }
        let matching = scenario
            .execution
            .validated_observations
            .iter()
            .filter(|observation| observation.contract.observation_id == *contract.id())
            .collect::<Vec<_>>();
        if matching.len() != 1 || matching[0].verdict != ObservationVerdict::Match {
            return Err(invalid_input(format!(
                "passed canonical evidence for `{}` lacks a matching required observation `{}`",
                scenario.metadata.execution_id,
                contract.id()
            )));
        }
    }
    Ok(())
}

fn validate_current_control(
    policy: &ScenarioEvidencePolicy,
    scenario: &QualificationScenario,
    control: &QualificationNegativeControl,
) -> Result<(), AcceptanceQualificationError> {
    let binding = policy
        .negative_control_binding(&control.control_id)
        .ok_or_else(|| {
            invalid_input(format!(
                "canonical evidence for `{}` carries unknown negative control `{}`",
                scenario.metadata.execution_id, control.control_id
            ))
        })?;
    let expected = binding.negative_control();
    if control.mutation_id != expected.mutation_id
        || control.oracle_id != expected.oracle_id
        || control.observation_id != *binding.oracle_observation_id()
        || control.attempt.execution_id != scenario.metadata.execution_id
        || control.attempt.authority_digest != scenario.authority.authority_digest
        || control.attempt.control_id != control.control_id
        || control.mutation.oracle_input_digest != control.attempt.attempt_digest
    {
        return Err(invalid_input(format!(
            "canonical negative control `{}` differs from its current catalog binding",
            control.control_id
        )));
    }
    if let Some(observations) = &control.attempt.observations {
        for observation in observations {
            validate_current_contract(
                policy,
                &scenario.metadata.execution_id,
                &observation.contract,
            )?;
        }
    }
    current_mutation(policy, control).map(|_| ())
}

fn current_mutation(
    policy: &ScenarioEvidencePolicy,
    control: &QualificationNegativeControl,
) -> Result<MutationEvidence, AcceptanceQualificationError> {
    let source = policy
        .negative_control_source(&control.control_id)
        .ok_or_else(|| {
            invalid_input(format!(
                "negative control `{}` is absent from the current policy",
                control.control_id
            ))
        })?;
    if !projected_source_matches(&control.mutation.source, &source) {
        return Err(invalid_input(format!(
            "negative control `{}` uses a stale or foreign mutation source",
            control.control_id
        )));
    }
    let mutation = MutationEvidence::new(
        control.mutation_id.clone(),
        source,
        control.attempt.attempt_digest.clone(),
        control.mutation.outcome,
    )
    .map_err(|error| invalid_input(error.to_string()))?;
    if mutation.digest() != &control.mutation.digest {
        return Err(invalid_input(format!(
            "negative control `{}` mutation digest differs from current inputs",
            control.control_id
        )));
    }
    Ok(mutation)
}

fn projected_source_matches(
    projected: &QualificationMutationSource,
    expected: &MutationSource,
) -> bool {
    match (projected, expected) {
        (
            QualificationMutationSource::CodeUnderTest { digest },
            MutationSource::CodeUnderTest(expected),
        ) => digest == expected,
        (
            QualificationMutationSource::ControlStimulus { control_id, digest },
            MutationSource::ControlStimulus(expected),
        ) => control_id == expected.control_id() && digest == expected.digest(),
        _ => false,
    }
}

fn validate_current_contract(
    policy: &ScenarioEvidencePolicy,
    execution_id: &ScenarioExecutionId,
    actual: &QualificationObservationContract,
) -> Result<(), AcceptanceQualificationError> {
    let Some(expected) = policy
        .observation_contract()
        .contract(&actual.observation_id)
    else {
        return Err(foreign_observation(execution_id));
    };
    if contract_matches(actual, expected) {
        Ok(())
    } else {
        Err(invalid_input(format!(
            "canonical observation contract `{}` for `{execution_id}` differs from current policy",
            actual.observation_id
        )))
    }
}

fn contract_matches(
    actual: &QualificationObservationContract,
    expected: &ObservationContract,
) -> bool {
    let authority_matches = match (&actual.authority, expected.authority()) {
        (None, None) => true,
        (Some(actual), Some(expected)) => {
            actual.kind == expected.kind()
                && actual.artifact_id.as_ref() == expected.artifact_id()
                && Some(&actual.digest) == expected.source_digest()
        }
        _ => false,
    };
    actual.observation_id == *expected.id()
        && actual.requirement == expected.requirement()
        && actual.unit == expected.unit()
        && actual.value_kind == expected.value_kind()
        && actual.expectation == *expected.expectation()
        && authority_matches
}

fn aggregate_projected_outcomes(rows: &[&QualificationScenario]) -> ValidationOutcome {
    let outcomes = rows
        .iter()
        .map(|scenario| scenario.execution.outcome)
        .collect::<Vec<_>>();
    aggregate_scenario_outcomes(&outcomes)
}

pub(super) fn aggregate_scenario_outcomes(outcomes: &[ScenarioOutcome]) -> ValidationOutcome {
    for outcome in [
        ScenarioOutcome::Failed,
        ScenarioOutcome::Disputed,
        ScenarioOutcome::Unavailable,
        ScenarioOutcome::Skipped,
    ] {
        if outcomes.contains(&outcome) {
            return validation_outcome(outcome);
        }
    }
    ValidationOutcome::Passed
}

const fn validation_outcome(outcome: ScenarioOutcome) -> ValidationOutcome {
    match outcome {
        ScenarioOutcome::Passed => ValidationOutcome::Passed,
        ScenarioOutcome::Failed => ValidationOutcome::Failed,
        ScenarioOutcome::Unavailable => ValidationOutcome::Unavailable,
        ScenarioOutcome::Skipped => ValidationOutcome::Skipped,
        ScenarioOutcome::Disputed => ValidationOutcome::Disputed,
    }
}

fn evidence_artifact(
    template: &EvidenceArtifactTemplate<'_>,
    fragment: &str,
) -> Result<EvidenceArtifact, AcceptanceQualificationError> {
    let locator = if template.append_scenario_locator {
        format!("{}#{fragment}", template.locator)
    } else {
        template.locator.to_owned()
    };
    EvidenceArtifact::new(locator, template.media_type, template.content.to_vec())
        .map_err(AcceptanceQualificationError::Evidence)
}

fn foreign_observation(execution_id: &ScenarioExecutionId) -> AcceptanceQualificationError {
    invalid_input(format!(
        "canonical evidence for `{execution_id}` carries an observation outside current policy"
    ))
}
