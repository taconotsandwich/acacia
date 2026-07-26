//! Physics steps: assert that a dynamic body integrates gravity while stepping
//! and that stepping the identical world is bit-deterministic across an
//! exit/re-enter cycle. They read the body's height back from the play-mode
//! snapshot `NodeFile`, whose `transform_3d.position` is written by the physics
//! writeback pass as an `f32` triple.

use acacia_acceptance::AcceptanceWorld;
use acacia_editor_play::PlayModeBackend;
use acacia_node::NodeFile;
use cucumber::then;

/// The authored start height of the falling body (see the `falling_body`
/// fixture world). Snapshots must show the body strictly below this once it has
/// fallen.
const FALL_START_Y: f32 = 10.0;

/// Extract the body's world-space height from a snapshot: the y component of the
/// first node carrying a 3D transform. The snapshot stores translation as an
/// `f32` triple, so the returned value is the exact `f32` the simulation
/// produced -- the unit the bit-identity check compares.
fn snapshot_body_y(snapshot: &NodeFile) -> f32 {
    snapshot
        .nodes
        .iter()
        .find_map(|node| {
            node.transform_3d
                .as_ref()
                .map(|transform| transform.position[1])
        })
        .expect("snapshot must contain a node carrying a 3D transform")
}

#[then("the falling body has dropped below y 9.5")]
fn dropped_below_threshold(world: &mut AcceptanceWorld) {
    let snapshot = world
        .backend
        .snapshot()
        .unwrap_or_else(|err| panic!("snapshot: {err}"));
    let y = snapshot_body_y(&snapshot);
    assert!(
        y < 9.5,
        "the body should have fallen below y 9.5 under gravity after stepping, y = {y}"
    );
    assert!(
        y < FALL_START_Y,
        "the body must have moved from its authored start height {FALL_START_Y}, y = {y}"
    );
    world.snapshot = Some(snapshot);
}

#[then("re-entering play mode and stepping 60 frames yields a bit-identical height")]
fn re_run_is_bit_identical(world: &mut AcceptanceWorld) {
    let first = world
        .snapshot
        .as_ref()
        .expect("the drop assertion runs first and records the initial snapshot");
    let first_bits = snapshot_body_y(first).to_bits();

    let node_file = world
        .world
        .clone()
        .expect("a fixture world must be loaded before re-entering play mode");

    world
        .backend
        .exit()
        .unwrap_or_else(|err| panic!("exit play mode: {err}"));
    let project_root = world
        .fixture
        .as_ref()
        .expect("the fixture working copy must live for the scenario")
        .working_root();
    world
        .backend
        .enter(&node_file, project_root)
        .unwrap_or_else(|err| panic!("re-enter play mode: {err}"));
    world
        .backend
        .step(60)
        .unwrap_or_else(|err| panic!("re-step 60 frames: {err}"));
    let second = world
        .backend
        .snapshot()
        .unwrap_or_else(|err| panic!("re-snapshot: {err}"));
    let second_bits = snapshot_body_y(&second).to_bits();

    assert_eq!(
        first_bits, second_bits,
        "stepping the identical world across an exit/re-enter cycle must reproduce \
         the exact f32 height (first bits {first_bits:#010x}, second bits {second_bits:#010x})"
    );
}
