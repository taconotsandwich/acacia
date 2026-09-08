use std::{cell::RefCell, path::Path, rc::Rc};

use crate::{
    collect_host_capability_probes,
    contract::runner_capability,
    executable_artifact::lock_test_environment,
    preflight_runner_capability_environment,
    scenario::{ScenarioCompletionSink, ScenarioPlan},
    AcceptanceWorld, CapabilityExecutionDecision, ExecutionTarget, FeatureCorpusSnapshot,
    ObservationVerdict, ReviewedNativeScriptAssertion, ScenarioCapability, ScenarioExecutionId,
};

#[test]
#[ignore = "requires the staged acceptance test worker and a qualified process containment probe"]
fn linked_native_lifecycle_uses_the_qualified_worker_fixture() {
    let _environment_lock = lock_test_environment();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let snapshot =
        FeatureCorpusSnapshot::capture(root.join("crates/acacia-acceptance/tests/features"))
            .unwrap();
    let reviewed = crate::checked_in_scenario_catalog()
        .review(&root, snapshot)
        .unwrap();
    let metadata = reviewed
        .metadata()
        .iter()
        .find(|metadata| metadata.scenario_id.as_str() == "runtime-native-script-lifecycle-001")
        .unwrap()
        .clone();
    let execution = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let requirements = [runner_capability(
        ScenarioCapability::CompleteDescendantContainment,
    )];
    let probes =
        collect_host_capability_probes(&requirements, ExecutionTarget::from_metadata(&metadata))
            .unwrap();
    let preflight = preflight_runner_capability_environment(&requirements, &probes)
        .require_available()
        .unwrap();
    let decision =
        CapabilityExecutionDecision::for_test(execution.clone(), preflight.outcomes().to_vec());
    let drafts = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&drafts);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, _| {
        recorded.borrow_mut().push(draft);
        Ok(())
    });
    let authority = reviewed.evidence_authority(&execution).unwrap();
    let observation_contract = authority.policy().observation_contract().clone();
    let plan = ScenarioPlan::new(execution, metadata, authority, None, decision, sink).unwrap();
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
        assert_eq!(
            observation.verdict(),
            ObservationVerdict::Match,
            "{observation:?}"
        );
    }
}
