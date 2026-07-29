use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    EvidenceArtifact, EvidenceBundle, EvidenceMapping, EvidenceSubject, OracleId, RunIdentity,
    TargetCardinality, ValidationOutcome,
};

use crate::{
    EvidenceReport, FixtureIdentity, ScenarioCatalog, ScenarioEvidence, ScenarioExecutionId,
    ScenarioMetadata,
};

use super::{invalid_input, AcceptanceQualificationError};

pub(super) struct EvidenceArtifactTemplate<'a> {
    pub(super) locator: &'a str,
    pub(super) media_type: &'a str,
    pub(super) content: Vec<u8>,
    pub(super) append_scenario_locator: bool,
}

pub(super) fn evidence_from_report(
    scenario_catalog: &ScenarioCatalog,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: &EvidenceReport,
    run: RunIdentity,
    artifact_template: EvidenceArtifactTemplate<'_>,
) -> Result<EvidenceBundle, AcceptanceQualificationError> {
    let reported = reported_by_execution_id(report)?;
    require_exact_execution_inventory(metadata, &reported)?;
    let mut mappings = Vec::with_capacity(metadata.len());
    for scenario in metadata {
        let fixture = fixtures
            .get(scenario.scenario_id.as_str())
            .expect("fixture set equality was checked");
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
        for (execution_id, row) in execution_ids.iter().zip(&rows) {
            validate_reported_metadata(scenario, fixture, execution_id, row)?;
        }
        let outcome = aggregate_row_outcomes(&rows);
        let observed_targets = execution_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let artifact = EvidenceArtifact::new(
            if artifact_template.append_scenario_locator {
                format!("{}#{}", artifact_template.locator, scenario.scenario_id)
            } else {
                artifact_template.locator.to_owned()
            },
            artifact_template.media_type,
            artifact_template.content.clone(),
        )?;
        let targets = TargetCardinality::new(
            format!("acceptance scenario {}", scenario.scenario_id),
            execution_ids.len(),
            observed_targets,
        )?;
        let oracle_id = OracleId::parse(scenario.scenario_id.as_str()).map_err(|error| {
            invalid_input(format!(
                "scenario `{}` cannot identify an acceptance oracle: {error}",
                scenario.scenario_id
            ))
        })?;
        let evidence_id = scenario_catalog
            .evidence_id(&scenario.scenario_id)
            .cloned()
            .ok_or_else(|| {
                invalid_input(format!(
                    "scenario `{}` has no closed-catalog evidence binding",
                    scenario.scenario_id
                ))
            })?;
        let subject = EvidenceSubject::new(
            evidence_id,
            scenario.requirement_id.clone(),
            oracle_id,
            scenario.environment.as_str(),
        )?;
        mappings.push(EvidenceMapping::new(
            &run, subject, outcome, artifact, targets,
        )?);
    }
    Ok(EvidenceBundle::new(run, mappings)?)
}

fn reported_by_execution_id(
    report: &EvidenceReport,
) -> Result<BTreeMap<ScenarioExecutionId, &ScenarioEvidence>, AcceptanceQualificationError> {
    let mut reported = BTreeMap::new();
    for scenario in report.scenarios() {
        let execution_id = scenario.execution_id().map_err(invalid_input)?;
        if reported.insert(execution_id.clone(), scenario).is_some() {
            return Err(invalid_input(format!(
                "acceptance report contains duplicate execution identity `{execution_id}`"
            )));
        }
    }
    Ok(reported)
}

fn require_exact_execution_inventory(
    metadata: &[ScenarioMetadata],
    reported: &BTreeMap<ScenarioExecutionId, &ScenarioEvidence>,
) -> Result<(), AcceptanceQualificationError> {
    let mut expected = BTreeSet::new();
    for execution_id in metadata.iter().flat_map(ScenarioMetadata::execution_ids) {
        if !expected.insert(execution_id.clone()) {
            return Err(invalid_input(format!(
                "validated metadata contains duplicate execution identity `{execution_id}`"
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
        "acceptance report execution inventory does not exactly match validated metadata; \
         missing={missing:?}, unexpected={unexpected:?}"
    )))
}

fn aggregate_row_outcomes(rows: &[&ScenarioEvidence]) -> ValidationOutcome {
    if rows
        .iter()
        .any(|scenario| scenario.outcome == ValidationOutcome::Failed)
    {
        ValidationOutcome::Failed
    } else if rows
        .iter()
        .any(|scenario| scenario.outcome == ValidationOutcome::Skipped)
    {
        ValidationOutcome::Skipped
    } else {
        ValidationOutcome::Passed
    }
}

fn validate_reported_metadata(
    expected: &ScenarioMetadata,
    expected_fixture: &FixtureIdentity,
    execution_id: &ScenarioExecutionId,
    actual: &ScenarioEvidence,
) -> Result<(), AcceptanceQualificationError> {
    let metadata_matches = expected.requirement_id == actual.requirement_id
        && expected.criticality == actual.criticality
        && expected.oracle_class == actual.oracle_class
        && expected.oracle_independence == actual.oracle_independence
        && expected.automation == actual.automation
        && expected.clock == actual.clock
        && expected.randomness == actual.randomness
        && expected.environment == actual.environment
        && expected.platform_target == actual.platform_target
        && expected.adapters == actual.adapters
        && expected.capabilities == actual.capabilities;
    if !metadata_matches {
        return Err(invalid_input(format!(
            "reported qualification metadata for `{execution_id}` differs from validated feature \
             metadata"
        )));
    }
    if expected_fixture != &actual.fixture {
        return Err(invalid_input(format!(
            "reported fixture identity for `{execution_id}` differs from resolved fixture identity"
        )));
    }
    Ok(())
}
