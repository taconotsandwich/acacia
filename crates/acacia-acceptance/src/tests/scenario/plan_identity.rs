use super::*;

fn scenario_plan(
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
) -> Result<ScenarioPlan, String> {
    let fixture = identify_fixture_source(
        "falling_body",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let authority_id = metadata
        .execution_ids()
        .into_iter()
        .next()
        .ok_or_else(|| "test scenario metadata has no execution identity".to_owned())?;
    let authority = test_evidence_authority(authority_id, metadata.clone());
    let decision = CapabilityExecutionDecision::for_test(execution_id.clone(), Vec::new());
    ScenarioPlan::new(
        execution_id,
        metadata,
        authority,
        Some(fixture),
        decision,
        ScenarioCompletionSink::from_recorder(|_, _, _| Ok(())),
    )
}

#[test]
fn scenario_plan_rejects_a_different_base_scenario_identity() {
    let metadata = metadata();
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("runtime-different-scenario-001").unwrap(),
    );

    let error = scenario_plan(execution_id, metadata).unwrap_err();

    assert!(error.contains("runtime-different-scenario-001"), "{error}");
    assert!(error.contains("runtime-scenario-scope-001"), "{error}");
}

#[test]
fn scenario_plan_rejects_a_case_identity_for_ordinary_metadata() {
    let metadata = metadata();
    let execution_id = ScenarioExecutionId::outline(
        metadata.scenario_id.clone(),
        crate::ScenarioCaseId::parse("unreviewed-case").unwrap(),
    );

    let error = scenario_plan(execution_id, metadata).unwrap_err();

    assert!(error.contains("unreviewed-case"), "{error}");
    assert!(error.contains("not declared by metadata"), "{error}");
}

#[test]
fn scenario_plan_accepts_only_reviewed_outline_cases() {
    let mut metadata = metadata();
    metadata.cases = vec![
        crate::ScenarioCaseMetadata::reviewed(
            crate::ScenarioCaseId::parse("reviewed-case").unwrap(),
            1,
        )
        .unwrap(),
    ];
    let reviewed = ScenarioExecutionId::outline(
        metadata.scenario_id.clone(),
        crate::ScenarioCaseId::parse("reviewed-case").unwrap(),
    );
    assert!(scenario_plan(reviewed, metadata.clone()).is_ok());

    let unreviewed = ScenarioExecutionId::outline(
        metadata.scenario_id.clone(),
        crate::ScenarioCaseId::parse("unreviewed-case").unwrap(),
    );
    assert!(scenario_plan(unreviewed, metadata).is_err());
}
