//! The running world sent as diffs: what the game spawns and destroys reaches
//! the editor, and a world that did not change sends nothing.

use acacia_editor_play::{PlayWorldDiff, PlayWorldQuery};
use acacia_node::NodeDimension;

use super::*;

fn since(revision: u64) -> PlayWorldQuery {
    PlayWorldQuery {
        since: revision,
        ..PlayWorldQuery::default()
    }
}

fn ids(diff: &PlayWorldDiff) -> Vec<Uuid> {
    diff.nodes.iter().map(|node| node.id).collect()
}

fn entered(world: &NodeFile) -> RuntimePlayBackend {
    let mut backend = RuntimePlayBackend::new();
    backend.enter(world, Path::new(".")).unwrap();
    backend
}

fn live_world(backend: &mut RuntimePlayBackend) -> &mut acacia_ecs::World {
    &mut backend
        .session
        .as_mut()
        .expect("an active session")
        .app
        .world
}

#[test]
fn an_unchanged_running_world_answers_an_empty_diff() {
    let mut backend = entered(&two_root_world());
    let whole = backend.snapshot_since(since(0)).unwrap();
    assert!(whole.reset);
    assert_eq!(whole.nodes.len(), 2, "both roots travel: {whole:?}");

    backend.step(3).unwrap();
    let diff = backend.snapshot_since(since(whole.revision)).unwrap();

    assert!(diff.is_empty(), "nothing changed, got {diff:?}");
    assert_eq!(diff.revision, whole.revision);
}

#[test]
fn a_node_the_game_spawns_travels_and_leaves_when_it_is_destroyed() {
    let mut backend = entered(&two_root_world());
    let whole = backend.snapshot_since(since(0)).unwrap();

    let world = live_world(&mut backend);
    let bullet = create_node(world, NodeDimension::D3);
    let id = world.assign_id(bullet);
    backend.step(1).unwrap();
    let spawned = backend.snapshot_since(since(whole.revision)).unwrap();

    assert!(!spawned.reset, "a spawn is a change, not a new world");
    assert_eq!(ids(&spawned), [id], "only the spawned node travels");
    assert!(
        backend
            .snapshot()
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.id == id),
        "the whole snapshot holds the spawned node too"
    );

    live_world(&mut backend).despawn(bullet);
    backend.step(1).unwrap();
    let destroyed = backend.snapshot_since(since(spawned.revision)).unwrap();

    assert!(destroyed.nodes.is_empty(), "got {destroyed:?}");
    assert_eq!(destroyed.removed, [id]);
}

#[test]
fn a_diff_needs_a_session() {
    let mut backend = RuntimePlayBackend::new();

    assert!(matches!(
        backend.snapshot_since(since(0)),
        Err(PlayError::NotActive)
    ));
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn the_camera_status_describes_the_running_world() {
    let mut backend = RuntimePlayBackend::new();
    assert_eq!(backend.camera_status(), None, "no session draws no camera");
    backend
        .set_viewport(PlayViewport {
            width: 320,
            height: 240,
            scale_factor: 1.0,
            focused: true,
        })
        .unwrap();
    backend.enter(&two_root_world(), Path::new(".")).unwrap();

    assert_eq!(
        backend.camera_status().as_deref(),
        Some("No enabled runtime camera | Camera2D 0 | Camera3D 0 | output 320x240 (1.33:1)")
    );
}
