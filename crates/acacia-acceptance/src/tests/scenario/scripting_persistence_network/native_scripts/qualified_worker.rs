use std::path::Path;

use crate::{
    AcceptanceWorld, CapabilityExecutionDecision, ExecutionTarget, ReviewedNativeScriptAssertion, ScenarioCapability,
    ScenarioExecutionId, collect_host_capability_probes, host_probe::runner_capability, load_features,
    parse_feature_metadata, preflight_runner_capability_environment, scenario::ScenarioPlan,
};

#[test]
#[ignore = "requires the staged acceptance test worker and a qualified process containment probe"]
fn linked_native_lifecycle_uses_the_qualified_worker_fixture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let features = load_features(&root.join("crates/acacia-acceptance/tests/features")).unwrap();
    let metadata = parse_feature_metadata(&features)
        .unwrap()
        .into_iter()
        .find(|metadata| metadata.scenario_id.as_str() == "runtime-native-script-lifecycle-001")
        .unwrap();
    let execution = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let requirements = [runner_capability(ScenarioCapability::CompleteDescendantContainment)];
    let probes = collect_host_capability_probes(&requirements, ExecutionTarget::from_metadata(&metadata)).unwrap();
    let preflight = preflight_runner_capability_environment(&requirements, &probes)
        .require_available()
        .unwrap();
    let decision = CapabilityExecutionDecision::for_test(execution.clone(), preflight.outcomes().to_vec());
    let plan = ScenarioPlan::new(execution, metadata, None, decision).unwrap();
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
}

#[test]
fn native_lifecycle_given_writes_project_manifest_once() {
    use std::collections::BTreeSet;

    use crate::{ClockControl, RandomnessControl, ScenarioAdapter, ScenarioId};

    let mut metadata = super::super::super::metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = ScenarioId::parse("runtime-native-script-lifecycle-001").unwrap();
    let scope = super::super::super::installed_constructed_scope_with_metadata(metadata);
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
