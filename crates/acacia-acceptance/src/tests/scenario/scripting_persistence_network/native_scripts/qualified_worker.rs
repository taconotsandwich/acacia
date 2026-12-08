use std::{cell::RefCell, path::Path, rc::Rc};

use crate::{
    AcceptanceWorld, CapabilityExecutionDecision, ExecutionTarget, FeatureCorpusSnapshot, ObservationVerdict,
    ReviewedNativeScriptAssertion, ScenarioCapability, ScenarioExecutionId, collect_host_capability_probes,
    contract::runner_capability,
    preflight_runner_capability_environment,
    scenario::{ScenarioCompletionSink, ScenarioPlan},
};

#[test]
#[ignore = "requires the staged acceptance test worker and a qualified process containment probe"]
fn linked_native_lifecycle_uses_the_qualified_worker_fixture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(root.join("crates/acacia-acceptance/tests/features")).unwrap();
    let reviewed = crate::checked_in_scenario_catalog().review(&root, snapshot).unwrap();
    let metadata = reviewed
        .metadata()
        .iter()
        .find(|metadata| metadata.scenario_id.as_str() == "runtime-native-script-lifecycle-001")
        .unwrap()
        .clone();
    let execution = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let requirements = [runner_capability(ScenarioCapability::CompleteDescendantContainment)];
    let probes = collect_host_capability_probes(&requirements, ExecutionTarget::from_metadata(&metadata)).unwrap();
    let preflight = preflight_runner_capability_environment(&requirements, &probes)
        .require_available()
        .unwrap();
    let decision = CapabilityExecutionDecision::for_test(execution.clone(), preflight.outcomes().to_vec());
    let drafts = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&drafts);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, _| {
        recorded.borrow_mut().push(draft);
        Ok(())
    });
    let authority = reviewed.evidence_authority(&execution).unwrap();
    let observation_contract = authority.policy().observation_contract().clone();
    let plan = ScenarioPlan::new(execution, metadata, authority, None, decision, sink).unwrap();
    crate::initialize_editor_registry();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    world.prepare_reviewed_native_script_given().unwrap();
    world.execute_reviewed_native_script_when().unwrap();
    for assertion in [
        ReviewedNativeScriptAssertion::LifecycleTrace,
        ReviewedNativeScriptAssertion::ScriptedEntityAbsent,
        ReviewedNativeScriptAssertion::NoNativeScriptFailure,
    ] {
        world.record_reviewed_native_script_then(assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());
    let drafts = drafts.borrow();
    assert_eq!(drafts.len(), 1);
    let draft = &drafts[0];
    assert!(draft.failures.is_empty(), "{draft:?}");
    assert!(draft.skips.is_empty(), "{draft:?}");
    let observations = observation_contract
        .finalize(draft.observations.clone(), &draft.artifacts)
        .unwrap();
    for observation in observations.observations() {
        assert_eq!(observation.verdict(), ObservationVerdict::Match, "{observation:?}");
    }
}

#[test]
fn native_lifecycle_given_writes_project_manifest_once() {
    use std::collections::BTreeSet;

    use crate::{ClockControl, GherkinScenarioId, RandomnessControl, ScenarioAdapter};

    let mut metadata = super::super::super::metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse("runtime-native-script-lifecycle-001").unwrap();
    let (scope, _) = super::super::super::installed_constructed_scope_with_metadata(metadata);
    let mut world = AcceptanceWorld {
        scope,
        ..AcceptanceWorld::default()
    };

    world.prepare_reviewed_native_script_given().unwrap();
    let manifest_path = world.scope.workspace_paths().unwrap().0.join("acacia.toml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap();
    assert!(manifest.contains("acacia-script-rs"), "{manifest}");
    assert!(world.scope.complete().unwrap().is_success());
}
