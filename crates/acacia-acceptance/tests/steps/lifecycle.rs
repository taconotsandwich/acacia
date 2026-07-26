//! Lifecycle steps: select a fixture project, enter play mode, step frames, and
//! read the world back. They mirror the direct-backend drive of
//! `acacia-editor-runtime`'s `render_frame` test (parse a `NodeFile`, enter,
//! step, snapshot) rather than any CLI path.

use std::path::{Path, PathBuf};

use acacia_acceptance::{resolve_fixture_source, AcceptanceWorld, FixtureWorkspace};
use acacia_editor_play::PlayModeBackend;
use acacia_node::{parse_node_file, read_node_file};
use cucumber::{given, then, when};

/// Startup world document a sample project exposes, relative to its root.
const STARTUP_WORLD: &str = "assets/worlds/main.acacia";

/// The repository's `samples/` directory, resolved from this crate's location
/// (`<repo>/crates/acacia-acceptance`).
fn samples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("acceptance crate lives at <repo>/crates/acacia-acceptance")
        .join("samples")
}

/// This crate's own `tests/fixtures/` directory, holding purpose-built authored
/// projects (e.g. the falling-body physics fixture) that live beside the tests
/// rather than in the shared `samples/`.
fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

#[given(expr = "the fixture project {word}")]
fn fixture_project(world: &mut AcceptanceWorld, name: String) {
    assert!(
        world.fixture.is_none(),
        "a scenario may select exactly one fixture project"
    );
    let source_root = resolve_fixture_source(&name, &fixtures_dir(), &samples_dir())
        .unwrap_or_else(|err| panic!("resolve fixture project {name}: {err}"));
    let fixture = FixtureWorkspace::copy_from(&source_root)
        .unwrap_or_else(|err| panic!("isolate fixture project {name}: {err}"));
    let world_path = fixture.working_root().join(STARTUP_WORLD);
    let source = read_node_file(&world_path)
        .unwrap_or_else(|err| panic!("read {}: {err}", world_path.display()));
    let node_file = parse_node_file(&source)
        .unwrap_or_else(|err| panic!("parse {}: {err}", world_path.display()));

    world.fixture = Some(fixture);
    world.world = Some(node_file);
}

#[given("the world is loaded into play mode")]
fn world_loaded(world: &mut AcceptanceWorld) {
    let node_file = world
        .world
        .clone()
        .expect("a fixture project must be selected before entering play mode");
    let project_root = world
        .fixture
        .as_ref()
        .expect("the selected fixture must retain its scenario-owned working copy")
        .working_root();
    world
        .backend
        .enter(&node_file, project_root)
        .unwrap_or_else(|err| panic!("enter play mode: {err}"));
    world.snapshot = Some(
        world
            .backend
            .snapshot()
            .unwrap_or_else(|err| panic!("snapshot initial play-mode state: {err}")),
    );
}

#[when(expr = "I step {int} frames")]
fn step_frames(world: &mut AcceptanceWorld, frames: u32) {
    world
        .backend
        .step(frames)
        .unwrap_or_else(|err| panic!("step {frames} frames: {err}"));
}

#[then("the snapshot contains at least one node")]
fn snapshot_non_empty(world: &mut AcceptanceWorld) {
    let snapshot = world
        .backend
        .snapshot()
        .unwrap_or_else(|err| panic!("snapshot: {err}"));
    assert!(
        !snapshot.nodes.is_empty(),
        "expected the play-mode snapshot to contain at least one node"
    );
    world.snapshot = Some(snapshot);
}
