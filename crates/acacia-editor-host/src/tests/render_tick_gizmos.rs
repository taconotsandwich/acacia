//! The Viewport runs the loaded gizmo drawers once for each edit-mode frame
//! it renders, one batch per script type.

use crate::test_support::world_view::TestWorldView;
use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::managed_editor::ExtensionProvider;
use crate::render_coordinator::VisibleRenderers;
use crate::render_coordinator::gizmos::{ExtensionGizmos, GizmoDrawing};
use acacia_editor::panels::{GAME_VIEW, VIEWPORT};
use acacia_editor::state::{EditorState, Node};
use acacia_editor::test_play_backend::Backend;
use acacia_editor_protocol::viewport::{GizmoBatch, GizmoBatchResult, GizmoShape};
use acacia_script_manifest::editor::GizmoDrawerDeclaration;

const TURRET: &str = "Game.Turret";
const BASE: &str = "6f1c3a52-6d0e-4f43-9d1a-0b6a3b1e7a01";
const SELECTED: &str = "6f1c3a52-6d0e-4f43-9d1a-0b6a3b1e7a02";
const OTHER: &str = "6f1c3a52-6d0e-4f43-9d1a-0b6a3b1e7a03";

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

fn turret(range: f64) -> acacia_binary::Value {
    acacia_binary::Value::Table(
        [("range".to_owned(), acacia_binary::Value::Float(range))]
            .into_iter()
            .collect(),
    )
}

/// A base at x = 10 with two turrets under it, the first selected, and a
/// node without the script.
fn turret_session() -> EditorSession {
    crate::initialize_editor_registry();
    let mut base = Node::new(BASE, "Base");
    base.position = [10.0, 0.0, 0.0];
    let mut selected = Node::new(SELECTED, "Selected Turret");
    selected.parent_id = Some(BASE.to_owned());
    selected.position = [0.0, 2.0, 0.0];
    selected.scripts.insert(TURRET.to_owned(), turret(4.0));
    let mut other = Node::new(OTHER, "Other Turret");
    other.parent_id = Some(BASE.to_owned());
    other.order = 1;
    other.scripts.insert(TURRET.to_owned(), turret(1.5));
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![base, selected, other]);
    state.select_node(SELECTED);
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(Backend::default()).unwrap();
    session
}

fn drawer(
    component: &str,
    type_name: &str,
    method: &str,
    selected: bool,
    not_selected: bool,
) -> GizmoDrawerDeclaration {
    GizmoDrawerDeclaration {
        component: component.to_owned(),
        type_name: type_name.to_owned(),
        method: method.to_owned(),
        selected,
        not_selected,
    }
}

/// Records each batch and draws one red line for it.
struct Recording {
    batches: Rc<RefCell<Vec<GizmoBatch>>>,
    errors: Vec<String>,
}

impl GizmoDrawing for Recording {
    fn draw(
        &mut self,
        _provider: ExtensionProvider,
        batch: &GizmoBatch,
    ) -> Result<GizmoBatchResult, crate::render_coordinator::gizmos::GizmoDrawError> {
        self.batches.borrow_mut().push(batch.clone());
        Ok(GizmoBatchResult {
            shapes: vec![GizmoShape::Line {
                from: [0.0; 3],
                to: [1.0, 0.0, 0.0],
                color: [1.0, 0.0, 0.0, 1.0],
            }],
            errors: self.errors.clone(),
        })
    }
}

fn install(
    render: &RenderCoordinator,
    drawers: &[GizmoDrawerDeclaration],
    providers: &[ExtensionProvider],
    errors: &[&str],
) -> Rc<RefCell<Vec<GizmoBatch>>> {
    let batches = Rc::new(RefCell::new(Vec::new()));
    render.set_extension_gizmos(ExtensionGizmos::new(
        drawers,
        providers,
        Box::new(Recording {
            batches: batches.clone(),
            errors: errors.iter().map(|error| (*error).to_owned()).collect(),
        }),
    ));
    batches
}

/// One tick with the Viewport, when shown, at a measured size.
fn tick(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: Some(RenderBufferMetrics::new(64, 64, 1.0)),
            asset_preview: None,
            game_view: None,
        },
        Instant::now(),
    )
}

/// Whether the tick rendered a Viewport frame.
fn rendered_world(update: &EditorFrameUpdate) -> bool {
    update.surfaces.viewport_view_mode.is_some()
}

#[test]
fn draw_gizmo_runs_once_per_rendered_frame_for_a_selected_target() {
    let render = render();
    let mut session = turret_session();
    let batches = install(
        &render,
        &[drawer(TURRET, "Game.Tools", "DrawRange", true, false)],
        &[ExtensionProvider::CoreClr],
        &[],
    );
    let mut dock = DockState::new();
    let mut rendered = 0;
    for _ in 0..3 {
        rendered += usize::from(rendered_world(&tick(&render, &mut session, &dock)));
    }
    dock.select_panel(GAME_VIEW);
    assert!(!dock.is_viewport_visible());
    for _ in 0..2 {
        assert!(!rendered_world(&tick(&render, &mut session, &dock)));
    }
    dock.select_panel(VIEWPORT);
    render.request_viewport(1);
    rendered += usize::from(rendered_world(&tick(&render, &mut session, &dock)));

    let batches = batches.borrow();
    assert!(rendered > 0, "the Viewport rendered no frame");
    assert_eq!(batches.len(), rendered, "one batch per rendered frame");
    for batch in batches.iter() {
        assert_eq!(batch.component, TURRET);
        assert_eq!(batch.runs.len(), 1);
        let run = &batch.runs[0];
        assert_eq!(
            (run.type_name.as_str(), run.method.as_str()),
            ("Game.Tools", "DrawRange")
        );
        assert_eq!(run.targets.len(), 1, "a Selected drawer draws the selected node only");
        let target = &batch.targets[run.targets[0]];
        assert_eq!(target.node, SELECTED);
        assert!(target.selected);
        assert_eq!(target.position, [10.0, 2.0, 0.0]);
        assert_eq!(target.fields, serde_json::json!({ "range": 4.0 }));
    }
    assert_eq!(
        render.test_views().viewport.extension_gizmos(),
        [GizmoShape::Line {
            from: [0.0; 3],
            to: [1.0, 0.0, 0.0],
            color: [1.0, 0.0, 0.0, 1.0],
        }]
    );
    render.shutdown();
}

#[test]
fn rust_gizmo_drawers_reach_the_viewport_drawing_backend() {
    let render = render();
    let mut session = turret_session();
    let batches = install(
        &render,
        &[drawer(TURRET, "editor::tools", "draw_range", true, true)],
        &[ExtensionProvider::Linked],
        &[],
    );
    let dock = DockState::new();
    let update = tick(&render, &mut session, &dock);
    assert!(rendered_world(&update));
    assert_eq!(batches.borrow().len(), 1);
    assert_eq!(render.test_views().viewport.extension_gizmos().len(), 1);
    assert!(update.surfaces.gizmo_errors.is_empty());
    render.shutdown();
}

#[test]
fn drawers_for_one_type_run_in_fixed_order() {
    let render = render();
    let mut session = turret_session();
    let batches = install(
        &render,
        &[
            drawer(TURRET, "Game.Tools", "DrawRange", true, false),
            drawer("Game.Spawner", "Game.Tools", "DrawSpawn", true, true),
            drawer(TURRET, "Game.Tools", "DrawAim", true, true),
            drawer(TURRET, "Game.Debug", "DrawLabel", false, true),
        ],
        &[ExtensionProvider::CoreClr; 4],
        &[],
    );
    let dock = DockState::new();
    let mut rendered = 0;
    for _ in 0..3 {
        render.request_viewport(1);
        rendered += usize::from(rendered_world(&tick(&render, &mut session, &dock)));
    }

    let batches = batches.borrow();
    assert!(rendered > 0, "the Viewport rendered no frame");
    assert_eq!(batches.len(), rendered, "a type no node carries runs no batch");
    for batch in batches.iter() {
        let nodes: Vec<&str> = batch.targets.iter().map(|target| target.node.as_str()).collect();
        assert_eq!(nodes, [SELECTED, OTHER]);
        let runs: Vec<(&str, &str, &[usize])> = batch
            .runs
            .iter()
            .map(|run| (run.type_name.as_str(), run.method.as_str(), run.targets.as_slice()))
            .collect();
        assert_eq!(
            runs,
            [
                ("Game.Tools", "DrawRange", &[0][..]),
                ("Game.Tools", "DrawAim", &[0, 1][..]),
                ("Game.Debug", "DrawLabel", &[1][..]),
            ]
        );
    }
    render.shutdown();
}

#[test]
fn both_providers_draw_and_a_drawer_error_is_reported_once() {
    let render = render();
    let mut session = turret_session();
    let batches = install(
        &render,
        &[
            drawer(TURRET, "Game.Tools", "DrawRange", true, true),
            drawer(TURRET, "game::tools", "draw_reach", true, true),
        ],
        &[ExtensionProvider::CoreClr, ExtensionProvider::Linked],
        &["Gizmo drawer 'Game.Tools.DrawRange' failed"],
    );
    let dock = DockState::new();
    let mut errors = Vec::new();
    for _ in 0..3 {
        render.request_viewport(1);
        errors.extend(tick(&render, &mut session, &dock).surfaces.gizmo_errors);
    }

    assert!(!batches.borrow().is_empty());
    assert!(
        batches
            .borrow()
            .iter()
            .any(|batch| batch.runs.iter().any(|run| run.method == "DrawRange"))
    );
    assert!(
        batches
            .borrow()
            .iter()
            .any(|batch| batch.runs.iter().any(|run| run.method == "draw_reach"))
    );
    assert_eq!(errors, ["Gizmo drawer 'Game.Tools.DrawRange' failed",]);
    render.shutdown();
}

#[test]
fn gizmo_world_transform_composes_parent_scale_and_bounds_cyclic_parents() {
    let batches = Rc::new(RefCell::new(Vec::new()));
    let mut gizmos = ExtensionGizmos::new(
        &[drawer(TURRET, "Game.Tools", "DrawRange", true, true)],
        &[ExtensionProvider::Linked],
        Box::new(Recording {
            batches: Rc::clone(&batches),
            errors: Vec::new(),
        }),
    )
    .expect("extension gizmos");

    let mut parent = Node::new(BASE, "Scaled Base");
    parent.position = [10.0, 0.0, 0.0];
    parent.scale = [2.0, 2.0, 2.0];
    let mut child = Node::new(SELECTED, "Turret");
    child.parent_id = Some(BASE.to_owned());
    child.position = [0.0, 3.0, 0.0];
    child.scripts.insert(TURRET.to_owned(), turret(2.0));
    let mut snapshot = EditorState::default().snapshot();
    snapshot.nodes = vec![parent, child].into();
    gizmos.draw(&snapshot);
    let composed = batches.borrow()[0].targets[0].clone();
    assert_eq!(composed.position, [10.0, 6.0, 0.0]);
    assert_eq!(composed.scale, [2.0, 2.0, 2.0]);

    batches.borrow_mut().clear();
    let mut first = Node::new(BASE, "Cycle A");
    first.parent_id = Some(SELECTED.to_owned());
    first.position = [1.0, 0.0, 0.0];
    first.scripts.insert(TURRET.to_owned(), turret(1.0));
    let mut second = Node::new(SELECTED, "Cycle B");
    second.parent_id = Some(BASE.to_owned());
    second.position = [0.0, 2.0, 0.0];
    snapshot.nodes = vec![first, second].into();
    gizmos.draw(&snapshot);
    let cyclic = batches.borrow()[0].targets[0].clone();
    assert_eq!(cyclic.position, [1.0, 2.0, 0.0]);
    assert_eq!(cyclic.scale, [1.0, 1.0, 1.0]);
}

#[test]
fn invalid_gizmo_shapes_are_dropped_and_reported_once_while_valid_shapes_draw() {
    struct Mixed {
        shapes: Vec<GizmoShape>,
    }

    impl GizmoDrawing for Mixed {
        fn draw(
            &mut self,
            _provider: ExtensionProvider,
            _batch: &GizmoBatch,
        ) -> Result<GizmoBatchResult, crate::render_coordinator::gizmos::GizmoDrawError> {
            Ok(GizmoBatchResult {
                shapes: self.shapes.clone(),
                errors: Vec::new(),
            })
        }
    }

    let mut gizmos = ExtensionGizmos::new(
        &[drawer(TURRET, "Game.Tools", "DrawMixed", true, true)],
        &[ExtensionProvider::CoreClr],
        Box::new(Mixed {
            shapes: vec![
                GizmoShape::WireDisc {
                    center: [0.0; 3],
                    normal: [0.0; 3],
                    radius: 1.0,
                    color: [1.0, 0.0, 0.0, 1.0],
                },
                GizmoShape::Marker {
                    position: [0.0; 3],
                    size_px: -4.0,
                    shape: "diamond".into(),
                    color: [1.0, 0.0, 0.0, 1.0],
                },
                GizmoShape::Marker {
                    position: [0.0; 3],
                    size_px: 8.0,
                    shape: "pentagon".into(),
                    color: [1.0, 0.0, 0.0, 1.0],
                },
                GizmoShape::Line {
                    from: [0.0; 3],
                    to: [1.0, 0.0, 0.0],
                    color: [0.0, 1.0, 0.0, 1.0],
                },
            ],
        }),
    )
    .expect("extension gizmos");

    let mut node = Node::new(SELECTED, "Turret");
    node.scripts.insert(TURRET.to_owned(), turret(1.0));
    let mut snapshot = EditorState::default().snapshot();
    snapshot.nodes = vec![node].into();

    let first = gizmos.draw(&snapshot);
    assert_eq!(first.errors.len(), 3, "{:?}", first.errors);
    assert_eq!(
        first.shapes,
        [GizmoShape::Line {
            from: [0.0; 3],
            to: [1.0, 0.0, 0.0],
            color: [0.0, 1.0, 0.0, 1.0],
        }],
        "only the valid line should pass"
    );

    let second = gizmos.draw(&snapshot);
    assert!(
        second.errors.is_empty(),
        "errors must be reported once: {:?}",
        second.errors
    );
    assert_eq!(second.shapes.len(), 1, "valid line should keep passing");
}
