//! Host-side instruction counts for showing an edited node in a World View that
//! holds a world: one reload of the world, one move in place, one move of a
//! gizmo drag, one edit of a component field and one node turned off through
//! the render coordinator and its views.

use std::hint::black_box;

use acacia_api_manifest::DescriptorManifest;
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor::state::{EditorState, Node};
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_host::world_view::WorldView;
use acacia_editor_host::world_view::factory::create_headless_world_view;
use acacia_node::{NodeComponentRegistry, NodeFile};
use criterion::{Bencher, Criterion, criterion_main, measurement::Measurement};
use uuid::Uuid;

const NODE_COUNT: usize = 1_000;
const DRAGGED_TO: [f32; 3] = [1.0, 2.0, 3.0];
const NO_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_SCALE: [f32; 3] = [1.0; 3];

fn node_id(index: usize) -> String {
    Uuid::from_u128(0x1000 + index as u128).to_string()
}

fn moved_id() -> String {
    node_id(NODE_COUNT - 1)
}

/// `NODE_COUNT` nodes, four under each node.
fn nodes() -> Vec<Node> {
    let mut nodes = Vec::with_capacity(NODE_COUNT);
    nodes.push(Node::new(node_id(0), "Root"));
    for index in 1..NODE_COUNT {
        let mut node = Node::new(node_id(index), format!("Node {index}"));
        node.parent_id = Some(node_id((index - 1) / 4));
        node.order = index as i32;
        nodes.push(node);
    }
    nodes
}

/// A session over a world of `nodes`, with a leaf selected for a gizmo to
/// drag or the Inspector to edit.
fn session_over(nodes: Vec<Node>, manifest: DescriptorManifest) -> EditorSession {
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.new_world("assets/worlds/bench.acacia");
    state.set_nodes(nodes);
    state.select_node(&moved_id());
    EditorSession::from_state(state)
}

fn session() -> EditorSession {
    session_over(nodes(), DescriptorManifest::new())
}

/// A session whose nodes each have a mesh renderer and the selected leaf a
/// point light, whose fields its manifest describes.
fn lit_session() -> EditorSession {
    let view = create_headless_world_view(64, 64);
    let registry = view
        .world()
        .and_then(|world| world.get_resource::<NodeComponentRegistry>())
        .expect("the view registers components");
    let mut manifest = DescriptorManifest::new();
    for name in ["MeshRenderer", "PointLight3D"] {
        let descriptor = registry.get_by_name(name).expect("the component is registered");
        manifest.components.push(descriptor.component_descriptor.clone());
    }
    let mut nodes = nodes();
    for node in &mut nodes {
        node.components
            .insert("MeshRenderer".into(), acacia_binary::Table::new().into());
    }
    let lit = nodes.last_mut().expect("the world has nodes");
    lit.components
        .insert("PointLight3D".into(), acacia_binary::Table::new().into());
    session_over(nodes, manifest)
}

fn light_intensity(view: &dyn WorldView) -> f32 {
    let world = view.world().expect("the view holds a world");
    let id = Uuid::parse_str(&moved_id()).expect("a node id");
    let entity = world.lookup_by_id(id).expect("the lit node is loaded");
    world
        .get_component::<acacia_light3d::PointLight3D>(entity)
        .expect("the node has a light")
        .intensity()
}

/// A coordinator whose views show the session's world.
fn shown(session: &mut EditorSession) -> RenderCoordinator {
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: create_headless_world_view(64, 64),
            asset_preview: create_headless_world_view(64, 64),
            game_view: create_headless_world_view(64, 64),
        }),
        0,
    );
    render.refresh_editor(session, &[EditorRefreshHint::World]);
    render
}

/// A view that shows the session's world, and the world with one leaf moved.
fn view_and_moved_world() -> (Box<dyn WorldView>, NodeFile) {
    let mut session = session();
    let mut view = create_headless_world_view(64, 64);
    view.reload_world(&session.to_node_file().expect("the world serializes"))
        .expect("the view loads the world");
    let moved = session.set_node_transform_preview(&moved_id(), DRAGGED_TO, NO_ROTATION, NO_SCALE);
    assert!(moved.is_success(), "the preview moves the node");
    (view, session.to_node_file().expect("the moved world serializes"))
}

fn assert_shows_the_move(view: &dyn WorldView) {
    let world = view.world().expect("the view holds a world");
    let id = Uuid::parse_str(&moved_id()).expect("a node id");
    let entity = world.lookup_by_id(id).expect("the moved node is loaded");
    let transform = world
        .get_component::<acacia_ecs::Transform3D>(entity)
        .expect("the moved node has a transform");
    assert_eq!(transform.local_position().to_array(), DRAGGED_TO);
}

/// Count `work` alone: `setup` and `check` stay outside the window.
fn count<S>(
    b: &mut Bencher<'_, Instructions>,
    mut setup: impl FnMut() -> S,
    mut work: impl FnMut(&mut S),
    mut check: impl FnMut(&S),
) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let mut state = setup();
            Instructions.start();
            work(black_box(&mut state));
            Instructions.end(());
            check(&state);
        }
        Instructions.zero()
    });
}

fn suite(c: &mut Criterion<Instructions>) {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_rendering_editor::register(registry);
        acacia_rendering3d_editor::register(registry);
    });
    let mut group = c.benchmark_group("editor_world_view_move");

    criterion_case!(group, "editor.world-view.reload.1000-nodes", |b| {
        count(
            b,
            view_and_moved_world,
            |(view, moved)| view.reload_world(moved).expect("the world reloads"),
            |(view, _)| assert_shows_the_move(&**view),
        );
    });

    criterion_case!(group, "editor.world-view.move-node.1000-nodes", |b| {
        count(
            b,
            || {
                let (view, moved) = view_and_moved_world();
                let id = Uuid::parse_str(&moved_id()).expect("a node id");
                let node = moved.nodes.into_iter().find(|node| node.id == id);
                (view, node.expect("the moved node is in the world"))
            },
            |(view, node)| {
                assert!(view.edit_nodes(std::slice::from_ref(node)), "the node moves in place");
            },
            |(view, _)| assert_shows_the_move(&**view),
        );
    });

    criterion_case!(group, "editor.world-view.gizmo-drag-move.1000-nodes", |b| {
        count(
            b,
            || {
                let mut session = session();
                let render = shown(&mut session);
                (session, render)
            },
            |(session, render)| {
                let moved = session.set_node_transform_preview(&moved_id(), DRAGGED_TO, NO_ROTATION, NO_SCALE);
                render.refresh_editor(session, &moved.refresh_hints);
            },
            |(_, render)| {
                render
                    .with_viewport_ref(assert_shows_the_move)
                    .expect("the coordinator has a viewport");
            },
        );
    });

    criterion_case!(group, "editor.world-view.field-edit.1000-nodes", |b| {
        count(
            b,
            || {
                let mut session = lit_session();
                let render = shown(&mut session);
                (session, render)
            },
            |(session, render)| {
                let edited = session.set_node_component_field(&moved_id(), "PointLight3D", "intensity", "1234");
                assert!(edited.is_success(), "the light takes the value");
                render.refresh_editor(session, &edited.refresh_hints);
            },
            |(_, render)| {
                assert_eq!(render.with_viewport_ref(light_intensity), Some(1234.0));
            },
        );
    });

    criterion_case!(group, "editor.world-view.turn-off-node.1000-nodes", |b| {
        count(
            b,
            || {
                let mut session = lit_session();
                let render = shown(&mut session);
                (session, render)
            },
            |(session, render)| {
                let turned = session.set_node_active(&moved_id(), false);
                assert!(turned.is_success(), "the node turns off");
                render.refresh_editor(session, &turned.refresh_hints);
            },
            |(_, render)| {
                let off = render.with_viewport_ref(|view| {
                    let world = view.world().expect("the view holds a world");
                    let id = Uuid::parse_str(&moved_id()).expect("a node id");
                    let entity = world.lookup_by_id(id).expect("the node is loaded");
                    world.get_component::<acacia_ecs::Disabled>(entity).is_some()
                });
                assert_eq!(off, Some(true));
            },
        );
    });

    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);
criterion_main!(benches);
