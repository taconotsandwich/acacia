//! Lifecycle steps: select a fixture project, enter play mode, step frames, and
//! read the world back. They mirror the direct-backend drive of
//! `acacia-editor-runtime`'s `render_frame` test (parse a `NodeFile`, enter,
//! step, snapshot) rather than any CLI path.

use acacia_acceptance::{AcceptanceWorld, FixtureSourceKind, FixtureWorkspace};
use acacia_node::{parse_node_file, read_node_file};
use cucumber::{given, then, when};

/// Startup world document a sample project exposes, relative to its root.
const STARTUP_WORLD: &str = "assets/worlds/main.acacia";

#[given(expr = "the local fixture project {word}")]
fn local_fixture_project(world: &mut AcceptanceWorld, name: String) {
    fixture_project(world, FixtureSourceKind::Local, name);
}

#[given(expr = "the shared sample project {word}")]
fn shared_sample_project(world: &mut AcceptanceWorld, name: String) {
    fixture_project(world, FixtureSourceKind::Shared, name);
}

fn fixture_project(world: &mut AcceptanceWorld, source_kind: FixtureSourceKind, name: String) {
    let identity = world
        .scope
        .fixture_identity(source_kind, &name)
        .unwrap_or_else(|error| panic!("select fixture project {name}: {error}"))
        .clone();
    let fixture = FixtureWorkspace::copy_from_identity(&identity)
        .unwrap_or_else(|err| panic!("isolate fixture project {name}: {err}"));
    world
        .scope
        .install_fixture(fixture)
        .unwrap_or_else(|error| panic!("install fixture project {name}: {error}"));
    let world_path = world
        .scope
        .fixture()
        .expect("the installed fixture must remain owned by the scenario")
        .working_root()
        .join(STARTUP_WORLD);
    let source = read_node_file(&world_path)
        .unwrap_or_else(|err| panic!("read {}: {err}", world_path.display()));
    let node_file = parse_node_file(&source)
        .unwrap_or_else(|err| panic!("parse {}: {err}", world_path.display()));

    world.world = Some(node_file);
}

#[given("the world is loaded into play mode")]
fn world_loaded(world: &mut AcceptanceWorld) {
    let node_file = world
        .world
        .clone()
        .expect("a fixture project must be selected before entering play mode");
    let entered = world
        .scope
        .runtime_play_mut()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .enter(&node_file)
        .unwrap_or_else(|err| panic!("enter play mode: {err}"));
    assert_eq!(
        entered.frame, 0,
        "a fresh play session must begin at frame 0"
    );
    world.frame = entered.frame;
    world.snapshot = Some(
        world
            .scope
            .runtime_play()
            .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
            .snapshot()
            .unwrap_or_else(|err| panic!("snapshot initial play-mode state: {err}")),
    );
}

#[when(expr = "I step {int} frames")]
fn step_frames(world: &mut AcceptanceWorld, frames: u32) {
    let expected = world
        .frame
        .checked_add(u64::from(frames))
        .expect("requested cumulative frame must fit in u64");
    let stepped = world
        .scope
        .runtime_play_mut()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .step(frames)
        .unwrap_or_else(|err| panic!("step {frames} frames: {err}"));
    assert_eq!(
        stepped.frame, expected,
        "the backend must report the exact requested cumulative frame"
    );
    world.frame = stepped.frame;
}

#[then("the snapshot contains at least one node after frame 5")]
fn snapshot_non_empty(world: &mut AcceptanceWorld) {
    assert_eq!(
        world.frame, 5,
        "the smoke scenario must prove that play mode advanced to frame 5"
    );
    let snapshot = world
        .scope
        .runtime_play()
        .unwrap_or_else(|error| panic!("select runtime-play adapter: {error}"))
        .snapshot()
        .unwrap_or_else(|err| panic!("snapshot: {err}"));
    assert!(
        !snapshot.nodes.is_empty(),
        "expected the play-mode snapshot to contain at least one node"
    );
    world.snapshot = Some(snapshot);
}
