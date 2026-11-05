use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    EvidenceArtifact, EvidenceBundle, EvidenceMapping, EvidenceSubject, TargetCardinality,
    ValidationOutcome,
};

use crate::{
    FixtureIdentity, ManualJudgment, ReviewedFeatureCorpus, ScenarioExecutionId, ScenarioMetadata,
    evidence::{
        MANUAL_EVIDENCE_MEDIA_TYPE, ManualQualificationProjection, ManualQualificationScenario,
    },
};

use crate::qualification::{AcceptanceQualificationError, invalid_input};

pub(in crate::qualification) fn evidence_from_manual_projection(
    reviewed: &ReviewedFeatureCorpus,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    projection: &ManualQualificationProjection,
    canonical_bytes: &[u8],
) -> Result<EvidenceBundle, AcceptanceQualificationError> {
    let reported = reported_by_execution_id(projection)?;
    require_exact_execution_inventory(metadata, &reported)?;
    let run = projection.run.clone();
    let mut mappings = Vec::with_capacity(metadata.len());
    for scenario in metadata {
        let fixture = fixtures.get(scenario.scenario_id.as_str()).ok_or_else(|| {
            invalid_input(format!(
                "manual scenario `{}` has no explicit fixture identity",
                scenario.scenario_id
            ))
        })?;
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
            validate_scenario(reviewed, scenario, fixture, row, projection)?;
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
        let targets = TargetCardinality::new(
            format!("acceptance scenario {}", scenario.scenario_id),
            execution_ids.len(),
            execution_ids.iter().map(ToString::to_string).collect(),
        )?;
        let subject = EvidenceSubject::new(
            policy.evidence_id().clone(),
            scenario.requirement_id.clone(),
            policy.oracle_id().clone(),
            scenario.environment.as_str(),
        )?;
        let artifact = EvidenceArtifact::new(
            format!(
                "{}#canonical-manual-evidence:{}",
                projection.artifact.locator(),
                scenario.scenario_id
            ),
            MANUAL_EVIDENCE_MEDIA_TYPE,
            canonical_bytes.to_vec(),
        )?;
        mappings.push(EvidenceMapping::new(
            &run,
            subject,
            aggregate_judgments(&rows),
            artifact,
            targets,
        )?);
    }
    Ok(EvidenceBundle::new(run, mappings)?)
}

fn reported_by_execution_id(
    projection: &ManualQualificationProjection,
) -> Result<BTreeMap<ScenarioExecutionId, &ManualQualificationScenario>, AcceptanceQualificationError>
{
    let mut reported = BTreeMap::new();
    for scenario in &projection.scenarios {
        let execution_id = scenario.metadata.execution_id.clone();
        if reported.insert(execution_id.clone(), scenario).is_some() {
            return Err(invalid_input(format!(
                "canonical manual evidence repeats execution identity `{execution_id}`"
            )));
        }
    }
    Ok(reported)
}

fn require_exact_execution_inventory(
    metadata: &[ScenarioMetadata],
    reported: &BTreeMap<ScenarioExecutionId, &ManualQualificationScenario>,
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
        "canonical manual execution inventory does not exactly match the reviewed target; \
         missing={missing:?}, unexpected={unexpected:?}"
    )))
}

fn validate_scenario(
    reviewed: &ReviewedFeatureCorpus,
    expected: &ScenarioMetadata,
    expected_fixture: &FixtureIdentity,
    actual: &ManualQualificationScenario,
    projection: &ManualQualificationProjection,
) -> Result<(), AcceptanceQualificationError> {
    let authority = reviewed
        .evidence_authority(&actual.metadata.execution_id)
        .map_err(invalid_input)?;
    let expected_row = expected_case_row_ordinal(expected, &actual.metadata.execution_id)?;
    let metadata_matches = actual.metadata.case_row_ordinal == expected_row
        && actual.metadata.reviewed_source_path.as_path() == authority.reviewed_source_path()
        && actual.metadata.source_line == expected.source_line as u64
        && actual.metadata.feature == expected.feature
        && actual.metadata.scenario == expected.scenario
        && actual.metadata.requirement_id == expected.requirement_id
        && actual.metadata.criticality == expected.criticality
        && actual.metadata.oracle_class == expected.oracle_class
        && actual.metadata.oracle_independence == expected.oracle_independence
        && actual.metadata.environment == expected.environment
        && actual.metadata.platform_target == expected.platform_target
        && actual.metadata.clock == expected.clock
        && actual.metadata.randomness == expected.randomness
        && actual.metadata.adapters == expected.adapters
        && actual.metadata.capabilities == expected.capabilities;
    if !metadata_matches {
        return Err(invalid_input(format!(
            "canonical manual metadata for `{}` differs from the reviewed feature corpus",
            actual.metadata.execution_id
        )));
    }

    let policy = authority.policy();
    let expected_observations = policy
        .oracle_observation_ids()
        .iter()
        .cloned()
        .collect::<Vec<_>>();
    let expected_controls = policy
        .negative_control_bindings()
        .iter()
        .map(|binding| binding.negative_control().id.clone())
        .collect::<Vec<_>>();
    let authority_matches = actual.authority.evidence_id == *policy.evidence_id()
        && actual.authority.oracle_id == *policy.oracle_id()
        && actual.authority.oracle_observation_ids == expected_observations
        && actual.authority.negative_control_ids == expected_controls
        && actual.authority.catalog_digest == *reviewed.catalog_digest()
        && actual.authority.policy_digest == policy.digest()
        && actual.authority.review_status == authority.review_status()
        && actual.authority.reviewed_source_digest == *authority.reviewed_source_digest()
        && actual.authority.feature_corpus_digest == *reviewed.digest()
        && actual.authority.fixture_inventory_digest == projection.subject.fixture_inventory_digest
        && actual.authority.authority_digest == *authority.digest();
    if !authority_matches {
        return Err(invalid_input(format!(
            "canonical manual authority for `{}` differs from the current reviewed authority",
            actual.metadata.execution_id
        )));
    }
    validate_fixture(&actual.metadata.execution_id, expected_fixture, actual)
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
                "manual execution identity `{execution_id}` has no reviewed Scenario Outline row"
            ))
        })
}

fn validate_fixture(
    execution_id: &ScenarioExecutionId,
    expected: &FixtureIdentity,
    actual: &ManualQualificationScenario,
) -> Result<(), AcceptanceQualificationError> {
    let files_match = actual.fixture.files.len() == expected.files.len()
        && actual
            .fixture
            .files
            .iter()
            .zip(&expected.files)
            .all(|(actual, expected)| {
                actual.relative_path == expected.relative_path
                    && actual.permission_mode == expected.permission_mode
                    && actual.byte_length == expected.byte_length
                    && actual.content_digest == expected.content_digest
                    && actual.contents == expected.contents
            });
    if actual.fixture.name == expected.name
        && actual.fixture.source_kind == expected.source_kind
        && actual.fixture.content_digest == expected.content_digest
        && files_match
    {
        Ok(())
    } else {
        Err(invalid_input(format!(
            "canonical manual fixture for `{execution_id}` differs from resolved fixture bytes"
        )))
    }
}

fn aggregate_judgments(rows: &[&ManualQualificationScenario]) -> ValidationOutcome {
    if rows
        .iter()
        .any(|scenario| scenario.judgment == ManualJudgment::DoesNotConform)
    {
        ValidationOutcome::Failed
    } else {
        ValidationOutcome::Passed
    }
}
