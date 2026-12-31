//! Host-side instruction counts for what the editor host does around a
//! session: keeping the scene view's world in step with the authored one on
//! each drawn frame, and showing the first move of a gizmo drag and a later
//! one.

use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor::state::{EditorState, Node};
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_host::viewport_preview::sync_authoring_viewport_preview;
use acacia_editor_host::viewport_preview_key::ViewportPreviewKey;
use acacia_editor_host::world_view::WorldView;
use acacia_editor_host::world_view::factory::create_headless_world_view;
use criterion::{Criterion, criterion_main};
use uuid::Uuid;

#[path = "support/counted.rs"]
mod counted;

use counted::count;

fn node_id(index: usize) -> String {
    Uuid::from_u128(0x1000 + index as u128).to_string()
}

struct ViewportPreviewState {
    session: EditorSession,
    renderer: Box<dyn WorldView>,
    active_key: Option<ViewportPreviewKey>,
}

/// A scene view that already shows the session's world of `node_count`
/// nodes, one of them selected.
fn setup_viewport_preview(node_count: usize) -> ViewportPreviewState {
    let root_id = node_id(0);
    let mut nodes = Vec::with_capacity(node_count);
    nodes.push(Node::new(&root_id, "Root"));
    for index in 1..node_count {
        let mut node = Node::new(node_id(index), format!("Node {index}"));
        node.parent_id = Some(root_id.clone());
        node.order = index as i32;
        nodes.push(node);
    }
    let mut state = EditorState::default();
    state.new_world("assets/worlds/bench.acacia");
    state.set_nodes(nodes);
    state.select_node(&node_id(node_count / 2));
    let session = EditorSession::from_state(state);
    let mut renderer = create_headless_world_view(64, 64);
    let mut active_key = None;
    let loaded = sync_authoring_viewport_preview(&session, &mut *renderer, &mut active_key).expect("world loads");
    assert!(loaded, "the first sync loads the world");
    ViewportPreviewState {
        session,
        renderer,
        active_key,
    }
}

struct GizmoDragState {
    session: EditorSession,
    render: RenderCoordinator,
    moved: String,
}

/// Views that show the session's world of `node_count` nodes, four under
/// each node, with a leaf for a gizmo to drag.
fn setup_gizmo_drag(node_count: usize) -> GizmoDragState {
    let mut nodes = Vec::with_capacity(node_count);
    nodes.push(Node::new(node_id(0), "Root"));
    for index in 1..node_count {
        let mut node = Node::new(node_id(index), format!("Node {index}"));
        node.parent_id = Some(node_id((index - 1) / 4));
        node.order = index as i32;
        nodes.push(node);
    }
    let moved = node_id(node_count - 1);
    let mut state = EditorState::default();
    state.new_world("assets/worlds/bench.acacia");
    state.set_nodes(nodes);
    state.select_node(&moved);
    let mut session = EditorSession::from_state(state);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: create_headless_world_view(64, 64),
            asset_preview: create_headless_world_view(64, 64),
            game_view: create_headless_world_view(64, 64),
        }),
        0,
    );
    render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    GizmoDragState { session, render, moved }
}

const DRAGGED_TO: [f32; 3] = [1.0, 2.0, 3.0];
const DRAGGED_ON_TO: [f32; 3] = [2.0, 3.0, 4.0];

/// One move of the drag, shown.
fn drag_to(state: &mut GizmoDragState, position: [f32; 3]) -> (bool, Vec<EditorRefreshHint>) {
    let moved = state
        .session
        .set_node_transform_preview(&state.moved, position, [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
    let hints = state.render.refresh_editor(&mut state.session, &moved.refresh_hints);
    (moved.is_success(), hints)
}

fn assert_dragged_to(state: &GizmoDragState, (moved, hints): &(bool, Vec<EditorRefreshHint>), position: [f32; 3]) {
    assert!(*moved, "the preview moves the node");
    assert!(hints.contains(&EditorRefreshHint::World));
    let nodes = state.session.editor_state().expanded_nodes();
    let node = nodes.iter().find(|node| node.id == state.moved);
    assert_eq!(node.map(|node| node.position), Some(position));
}

fn suite(c: &mut Criterion<Instructions>) {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let mut group = c.benchmark_group("editor_host");

    criterion_case!(group, "editor.host.viewport-preview.unchanged.1000-nodes", |b| {
        count(
            b,
            || setup_viewport_preview(1_000),
            |state| sync_authoring_viewport_preview(&state.session, &mut *state.renderer, &mut state.active_key),
            |state, reloaded| {
                assert!(!reloaded.as_ref().expect("world syncs"), "an unchanged world is kept");
                assert_eq!(state.active_key, Some(ViewportPreviewKey::World));
                assert_eq!(state.renderer.selection(), [node_id(500)]);
            },
        );
    });

    criterion_case!(group, "editor.host.gizmo-drag-move.1000-nodes", |b| {
        count(
            b,
            || setup_gizmo_drag(1_000),
            |state| drag_to(state, DRAGGED_TO),
            |state, shown| assert_dragged_to(state, shown, DRAGGED_TO),
        );
    });

    criterion_case!(group, "editor.host.gizmo-drag-move.later.1000-nodes", |b| {
        count(
            b,
            || {
                let mut state = setup_gizmo_drag(1_000);
                let shown = drag_to(&mut state, DRAGGED_TO);
                assert_dragged_to(&state, &shown, DRAGGED_TO);
                state
            },
            |state| drag_to(state, DRAGGED_ON_TO),
            |state, shown| assert_dragged_to(state, shown, DRAGGED_ON_TO),
        );
    });

    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);
criterion_main!(benches);
