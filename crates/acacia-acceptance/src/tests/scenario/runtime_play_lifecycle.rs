use std::path::Path;

use acacia_editor_play::PlayError;
use acacia_node::{NodeFile, parse_node_file, read_node_file};

use super::*;
use crate::{
    ArtifactLogicalPath, ArtifactMediaType, ObservationId, ObservationUnit, ObservationValue,
    ObservedObservation, ScenarioArtifact, ScenarioArtifactId,
};

const FRAME_COUNT: u32 = 3;
const FIXTURE_NAME: &str = "sample-core";
const WORLD_PATH: &str = "assets/worlds/main.acacia";
const EXPECTED_RUNTIME_WORLD: &str = r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = 1

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LifecycleState {
    Inactive,
    Active(u64),
}

#[test]
fn runtime_play_lifecycle_preserves_the_reviewed_public_projection() {
    crate::initialize_editor_registry();
    let (mut scope, recorded) = installed_shared_scope();
    let source_identity = scope.plan().fixture().clone();
    let authored_source = read_and_parse(&source_identity.source_path.join(WORLD_PATH));
    let authored_projection = project_complete_node_file(&authored_source).unwrap();
    let expected_runtime = parse_node_file(EXPECTED_RUNTIME_WORLD).unwrap();
    let reviewed_runtime_projection = project_complete_node_file(&expected_runtime).unwrap();
    assert_reviewed_core_roots(&authored_source);
    assert_reviewed_core_roots(&expected_runtime);

    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();
    let copied_authored = read_and_parse(&working_root.join(WORLD_PATH));
    assert_eq!(
        project_complete_node_file(&copied_authored).unwrap(),
        authored_projection,
        "the isolated authored world must exactly match the independently parsed source"
    );
    let installation = scope.runtime_play().unwrap().installation();
    assert_eq!(installation.filesystem_root(), working_root.as_path());
    assert_eq!(
        installation.clock(),
        InstalledClockControl::FixedSeconds {
            seconds_bits: (1.0_f32 / 60.0).to_bits(),
        }
    );
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);

    let mut states = vec![LifecycleState::Inactive];
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));

    let entered = scope
        .runtime_play_mut()
        .unwrap()
        .enter(&copied_authored)
        .unwrap();
    states.push(LifecycleState::Active(entered.frame));
    assert_eq!(entered.frame, 0);
    let frame_zero = scope.runtime_play().unwrap().snapshot().unwrap();
    assert_exact_projection(&frame_zero, &reviewed_runtime_projection);

    let stepped = scope.runtime_play_mut().unwrap().step(FRAME_COUNT).unwrap();
    states.push(LifecycleState::Active(stepped.frame));
    assert_eq!(stepped.frame, u64::from(FRAME_COUNT));
    let frame_three = scope.runtime_play().unwrap().snapshot().unwrap();
    assert_exact_projection(&frame_three, &reviewed_runtime_projection);

    scope.runtime_play_mut().unwrap().exit().unwrap();
    states.push(LifecycleState::Inactive);
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));
    assert_eq!(
        states,
        [
            LifecycleState::Inactive,
            LifecycleState::Active(0),
            LifecycleState::Active(3),
            LifecycleState::Inactive,
        ]
    );

    let reentered = scope
        .runtime_play_mut()
        .unwrap()
        .enter(&copied_authored)
        .unwrap();
    assert_eq!(reentered.frame, 0);
    let reentered_snapshot = scope.runtime_play().unwrap().snapshot().unwrap();
    let reentered_projection = project_complete_node_file(&reentered_snapshot).unwrap();
    assert_eq!(reentered_projection, reviewed_runtime_projection);
    assert_reviewed_core_roots(&reentered_snapshot);

    let observation = ObservedObservation::new(
        ObservationId::parse("scenario.result").unwrap(),
        ObservationUnit::Unitless,
        ObservationValue::Bool(true),
    );
    scope.record_observation(observation.clone()).unwrap();
    let artifact_id = ScenarioArtifactId::parse("runtime.lifecycle.reentered").unwrap();
    let artifact = ScenarioArtifact::from_bytes(
        artifact_id.clone(),
        ArtifactLogicalPath::parse("snapshots/runtime-lifecycle-reentered.json").unwrap(),
        ArtifactMediaType::parse("application/json").unwrap(),
        reentered_projection.canonical_public_bytes(),
    );
    scope.record_artifact(artifact).unwrap();

    let report = scope.complete().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(!scenario_root.exists());
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));
    source_identity.validate_current_source().expect(
        "shared core source path, bytes, digests, and permission modes must remain unchanged",
    );

    let records = recorded.borrow();
    assert_eq!(records.len(), 1);
    let (draft, recorded_report) = &records[0];
    assert_eq!(recorded_report, &report);
    assert_eq!(
        draft.workspace_root.as_deref(),
        Some(working_root.as_path())
    );
    assert_eq!(draft.installed_adapters, [installation]);
    assert_eq!(draft.observations, [observation]);
    assert_eq!(
        draft.artifacts.get(&artifact_id).unwrap().bytes(),
        reentered_projection.canonical_public_bytes()
    );
}

fn installed_shared_scope() -> (ScenarioScope, CompletionRecords) {
    let (plan, recorded) =
        plan_with_completion_from(FIXTURE_NAME, FixtureSourceKind::Shared, metadata());
    let mut scope = ScenarioScope::default();
    scope.install(plan).unwrap();
    (scope, recorded)
}

fn read_and_parse(path: &Path) -> NodeFile {
    parse_node_file(&read_node_file(path).unwrap()).unwrap()
}

fn assert_exact_projection(world: &NodeFile, expected: &RuntimeNodeFileProjection) {
    assert_eq!(project_complete_node_file(world).unwrap(), *expected);
    assert_reviewed_core_roots(world);
}

fn assert_reviewed_core_roots(world: &NodeFile) {
    let roots = project_world_roots(world);
    assert_eq!(roots.world_name(), "main");
    assert_eq!(roots.roots().len(), 1);
    assert_eq!(roots.roots()[0].source_index(), 0);
    assert_eq!(roots.roots()[0].name(), "Root");
    assert_eq!(roots.roots()[0].dimension(), "3d");
}
