//! Physics steps: assert that a dynamic body integrates gravity, that a fresh
//! play session starts from authored state, and that equivalent frame
//! partitions produce the same transform bits. The oracles compare observable
//! runtime snapshots with either the independently parsed authored fixture or
//! an equivalent run driven through a different call partition.

use acacia_acceptance::AcceptanceWorld;
use acacia_node::NodeFile;
use cucumber::then;

/// The authored start height of the falling body (see the `falling_body`
/// fixture world). Snapshots must show the body strictly below this once it has
/// fallen.
const FALL_START_Y: f32 = 10.0;

const FALLING_BODY_NAME: &str = "FallingBody";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TransformBits {
    position: [u32; 3],
    rotation: [u32; 4],
    scale: [u32; 3],
}

fn body_transform_bits(snapshot: &NodeFile) -> TransformBits {
    let transform = snapshot
        .nodes
        .iter()
        .find(|node| node.name == FALLING_BODY_NAME)
        .and_then(|node| node.transform_3d.as_ref())
        .expect("snapshot must contain FallingBody with a 3D transform");
    TransformBits {
        position: transform.position.map(f32::to_bits),
        rotation: transform.rotation.map(f32::to_bits),
        scale: transform.scale.map(f32::to_bits),
    }
}

fn snapshot_body_y(snapshot: &NodeFile) -> f32 {
    snapshot
        .nodes
        .iter()
        .find(|node| node.name == FALLING_BODY_NAME)
        .and_then(|node| node.transform_3d.as_ref())
        .map(|transform| transform.position[1])
        .expect("snapshot must contain FallingBody with a 3D transform")
}

fn current_snapshot(world: &AcceptanceWorld, context: &str) -> NodeFile {
    world
        .scope
        .runtime_play()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .snapshot()
        .unwrap_or_else(|err| panic!("{context}: {err}"))
}

fn authored_transform(world: &AcceptanceWorld) -> TransformBits {
    body_transform_bits(
        world
            .world
            .as_ref()
            .expect("a fixture world must be loaded before inspecting authored state"),
    )
}

fn reenter_authored_world(world: &mut AcceptanceWorld) {
    world
        .scope
        .runtime_play_mut()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .exit()
        .unwrap_or_else(|err| panic!("exit play mode: {err}"));
    let node_file = world
        .world
        .as_ref()
        .expect("a fixture world must remain available for a fresh play session");
    let entered = world
        .scope
        .runtime_play_mut()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .enter(node_file)
        .unwrap_or_else(|err| panic!("re-enter play mode: {err}"));
    assert_eq!(
        entered.frame, 0,
        "a fresh play session must restart at frame 0"
    );
    world.frame = entered.frame;
}

#[then("the falling body has dropped below y 9.5")]
fn dropped_below_threshold(world: &mut AcceptanceWorld) {
    let authored_y = snapshot_body_y(
        world
            .world
            .as_ref()
            .expect("gravity oracle requires the independently parsed authored world"),
    );
    assert_eq!(
        authored_y.to_bits(),
        FALL_START_Y.to_bits(),
        "the authored FallingBody Y must be exactly 10.0 before runtime comparison"
    );
    let snapshot = current_snapshot(world, "snapshot after gravity integration");
    let y = snapshot_body_y(&snapshot);
    assert!(
        y < 9.5,
        "the body should have fallen below y 9.5 under gravity after stepping, y = {y}"
    );
    assert!(
        authored_y - y > 0.5,
        "the body must move downward by more than 0.5 from authored y {authored_y}, y = {y}"
    );
    world.snapshot = Some(snapshot);
}

#[then("exiting and re-entering play mode restores the authored body transform bit-identically")]
fn reentry_restores_authored_transform(world: &mut AcceptanceWorld) {
    let authored = authored_transform(world);
    let initial = world
        .snapshot
        .clone()
        .expect("entering play mode must record its initial observable state");
    let mutated = current_snapshot(world, "snapshot before leaving the mutated play session");
    let mutated = body_transform_bits(&mutated);
    assert_ne!(
        mutated, authored,
        "the first run must mutate the body transform or the reset oracle is vacuous"
    );

    reenter_authored_world(world);
    let restored = current_snapshot(world, "snapshot immediately after re-entering play mode");
    let restored_bits = body_transform_bits(&restored);

    assert_eq!(
        restored, initial,
        "a fresh play session must reproduce the complete initial observable node snapshot"
    );
    assert_eq!(
        restored_bits, authored,
        "a fresh play session must reconstruct all FallingBody transform f32 values \
         from the independently parsed authored fixture"
    );
    world.snapshot = Some(restored);
}

#[then(
    "stepping the same authored world as 30 and 30 frames yields a bit-identical body transform"
)]
fn equivalent_frame_partitions_are_bit_identical(world: &mut AcceptanceWorld) {
    let authored = authored_transform(world);
    let contiguous = current_snapshot(world, "snapshot after one 60-frame step");
    let contiguous_bits = body_transform_bits(&contiguous);
    assert_ne!(
        contiguous_bits, authored,
        "the 60-frame run must mutate the body transform or partition equivalence is vacuous"
    );

    reenter_authored_world(world);
    let first_partition = world
        .scope
        .runtime_play_mut()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .step(30)
        .unwrap_or_else(|err| panic!("first partition of 30 frames: {err}"));
    assert_eq!(
        first_partition.frame, 30,
        "the first partition must advance the fresh session to frame 30"
    );
    let second_partition = world
        .scope
        .runtime_play_mut()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .step(30)
        .unwrap_or_else(|err| panic!("second partition of 30 frames: {err}"));
    assert_eq!(
        second_partition.frame, 60,
        "the second partition must advance the same session to frame 60"
    );
    let partitioned = current_snapshot(world, "snapshot after two 30-frame steps");
    let partitioned_bits = body_transform_bits(&partitioned);

    assert_eq!(
        partitioned, contiguous,
        "one 60-frame call and two 30-frame calls must produce the same complete \
         observable node snapshot"
    );
    assert_eq!(
        partitioned_bits, contiguous_bits,
        "one 60-frame call and two 30-frame calls must produce identical position, \
         rotation, and scale bits for FallingBody"
    );
    world.snapshot = Some(partitioned);
}
