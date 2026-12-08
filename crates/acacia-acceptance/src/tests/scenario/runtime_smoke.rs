use std::path::Path;

use acacia_editor_play::PlayError;
use acacia_node::{parse_node_file, read_node_file};

use super::*;
use crate::{FixtureSourceKind, identify_fixture_source, project_world_roots};

const CORE_SAMPLE: &str = "sample-core";
const STARTUP_WORLD: &str = "assets/worlds/main.acacia";

#[test]
fn shared_core_smoke_reports_the_exact_frame_five_root_projection() {
    crate::initialize_editor_registry();
    let (plan, recorded) = plan_with_completion_from(CORE_SAMPLE, FixtureSourceKind::Shared, metadata());
    let mut scope = ScenarioScope::default();
    scope.install(plan).unwrap();
    let source_identity = scope.plan().fixture().clone();
    let scenario_root = install_planned_workspace(&mut scope);
    let world_path = scope.fixture().unwrap().working_root().join(STARTUP_WORLD);
    let authored = parse_node_file(&read_node_file(&world_path).unwrap()).unwrap();

    let entered = scope.runtime_play_mut().unwrap().enter(&authored).unwrap();
    assert_eq!(entered.frame, 0, "the first play session must enter at frame 0");

    let stepped = scope.runtime_play_mut().unwrap().step(5).unwrap();
    assert_eq!(
        stepped.frame, 5,
        "one exact five-frame step must report cumulative frame 5"
    );
    let snapshot = scope.runtime_play().unwrap().snapshot().unwrap();
    let projection = project_world_roots(&snapshot);

    assert_eq!(projection.world_name(), "main");
    assert_eq!(
        projection.roots().len(),
        1,
        "the shared core fixture must expose exactly its one authored root"
    );
    let root = &projection.roots()[0];
    assert_eq!(root.source_index(), 0);
    assert_eq!(root.name(), "Root");
    assert_eq!(root.dimension(), "3d");

    // This is deliberately a fixture-specific root projection. It does not
    // impose a one-root rule on other authored worlds.
    let report = scope.complete().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(!scenario_root.exists());
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));
    assert_eq!(recorded.borrow().len(), 1);

    let recaptured = identify_fixture_source(
        CORE_SAMPLE,
        FixtureSourceKind::Shared,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    assert_eq!(
        recaptured, source_identity,
        "runtime smoke must leave the shared source identity, exact bytes, and permission modes \
         unchanged"
    );
}

#[test]
fn reviewed_runtime_smoke_driver_executes_two_givens_and_rejects_extra() {
    use std::collections::BTreeSet;

    use crate::{
        AcceptanceWorld, ClockControl, FixedTimestep, GherkinScenarioId, RandomnessControl, ReviewedRuntimeAssertion,
        ScenarioAdapter,
    };

    crate::initialize_editor_registry();
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse("runtime-play-smoke-001").unwrap();
    let (plan, _) = plan_with_completion_from(CORE_SAMPLE, FixtureSourceKind::Shared, metadata);
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();

    world.prepare_reviewed_runtime_given().unwrap();
    world.prepare_reviewed_runtime_given().unwrap();
    world.execute_reviewed_runtime_when().unwrap();
    world
        .record_reviewed_runtime_then(ReviewedRuntimeAssertion::SmokeProjection)
        .unwrap();
    world
        .record_reviewed_runtime_then(ReviewedRuntimeAssertion::FixtureUnchanged)
        .unwrap();
    assert!(
        world
            .prepare_reviewed_runtime_given()
            .unwrap_err()
            .contains("closed contract")
    );
    assert!(world.scope.complete().unwrap().is_success());
}
