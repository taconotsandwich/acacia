use std::path::Path;

use acacia_editor_play::PlayError;
use acacia_node::{parse_node_file, read_node_file};

use super::*;
use crate::{FixtureSourceKind, identify_fixture_source, project_named_3d_node};

const FALLING_BODY_FIXTURE: &str = "falling_body";
const FALLING_BODY_NODE: &str = "FallingBody";
const STARTUP_WORLD: &str = "assets/worlds/main.acacia";

#[test]
fn fresh_play_restores_only_the_reviewed_authored_node_projection() {
    let (mut scope, recorded) = installed_scope(FALLING_BODY_FIXTURE);
    let source_identity = scope.plan().fixture().clone();
    let scenario_root = install_planned_workspace(&mut scope);
    let world_path = scope.fixture().unwrap().working_root().join(STARTUP_WORLD);
    let authored_world = parse_node_file(&read_node_file(&world_path).unwrap()).unwrap();

    // Capture the authored oracle from the isolated fixture before either play
    // session exists, rather than deriving it from a runtime snapshot.
    let authored = project_named_3d_node(&authored_world, FALLING_BODY_NODE).unwrap();
    let first_enter = scope
        .runtime_play_mut()
        .unwrap()
        .enter(&authored_world)
        .unwrap();
    assert_eq!(
        first_enter.frame, 0,
        "the first play session must enter at frame 0"
    );

    let stepped = scope.runtime_play_mut().unwrap().step(60).unwrap();
    assert_eq!(
        stepped.frame, 60,
        "one exact sixty-frame step must report cumulative frame 60"
    );
    let mutated_world = scope.runtime_play().unwrap().snapshot().unwrap();
    let mutated = project_named_3d_node(&mutated_world, FALLING_BODY_NODE).unwrap();
    assert_ne!(
        mutated.transform().position_bits(),
        authored.transform().position_bits(),
        "the frame-60 position must differ from authored position or reset is vacuous"
    );

    scope.runtime_play_mut().unwrap().exit().unwrap();
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));
    let fresh_enter = scope
        .runtime_play_mut()
        .unwrap()
        .enter(&authored_world)
        .unwrap();
    assert_eq!(
        fresh_enter.frame, 0,
        "a fresh play session must report frame 0"
    );
    let fresh_world = scope.runtime_play().unwrap().snapshot().unwrap();
    let fresh = project_named_3d_node(&fresh_world, FALLING_BODY_NODE).unwrap();

    // These are the complete reviewed reset fields. Deliberately avoid
    // comparing NodeFile or component/cache state that this contract does not
    // claim to restore.
    assert_eq!(fresh.name(), authored.name());
    assert_eq!(fresh.dimension(), authored.dimension());
    assert_eq!(
        fresh.transform().position_bits(),
        authored.transform().position_bits()
    );
    assert_eq!(
        fresh.transform().rotation_bits(),
        authored.transform().rotation_bits()
    );
    assert_eq!(
        fresh.transform().scale_bits(),
        authored.transform().scale_bits()
    );

    let report = scope.complete().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(!scenario_root.exists());
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));
    assert_eq!(recorded.borrow().len(), 1);

    let recaptured = identify_fixture_source(
        FALLING_BODY_FIXTURE,
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    assert_eq!(
        recaptured, source_identity,
        "runtime reset must leave the local source identity, exact bytes, and permission modes \
         unchanged"
    );
}
