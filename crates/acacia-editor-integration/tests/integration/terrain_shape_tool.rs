//! The terrain editor's shape tool in the World View, through a live editor
//! host, the managed editor and the 2D renderer's World View.

use acacia_core::Vector2;
use acacia_core::engine::{ToGlam, ToScript};
use std::sync::{Arc, Mutex};

use crate::editor_driver::managed_session_turn;
use acacia_editor::{
    session::EditorSession,
    state::{EditorState, Node, NodeDimension},
};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::{
        CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
        fixture::{build_fixture_assembly, managed_editor_dir},
    },
    session_thread::SessionThread,
    viewport_contract::ViewportViewMode,
    viewport_input::{WorldPointer, WorldPointerPhase},
};
use acacia_editor_protocol::{
    EditorHostRequest,
    viewport::{GizmoMarkerShape, ToolHandle, ToolHandleKind, ToolModifiers, ToolShape},
};
use acacia_node::NodeComponent;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use acacia_terrain2d::{ShapePointStyle, Terrain2D};
use acacia_terrain2d_editor as _;
use glam::{Mat4, Vec2};

#[path = "terrain_shape_tool/edges.rs"]
mod edges;

const TOOL: &str = "acacia.terrain2d.shape";

fn linear(position: Vec2) -> SplinePoint2D {
    SplinePoint2D {
        position: position.to_script(),
        ..SplinePoint2D::default()
    }
}

fn square() -> Vec<SplinePoint2D> {
    [(-0.75, -0.75), (0.75, -0.75), (0.75, 0.75), (-0.75, 0.75)]
        .map(|(x, y)| linear(Vec2::new(x, y)))
        .to_vec()
}

fn spline(points: &[SplinePoint2D], closed: bool) -> Spline2D {
    Spline2D::default()
        .with_points(points.to_vec())
        .unwrap()
        .with_closed(closed)
}

/// A live editor whose World View shows one Terrain2D, selected, framed so a
/// world unit spans 128 of the view's 256 pixels.
struct ShapeTools {
    thread: SessionThread,
    node: String,
    /// The shapes the tool last handed the World View to draw.
    shapes: Arc<Mutex<Vec<ToolShape>>>,
    /// The declarative handles the tool last handed the World View to draw.
    handles: Arc<Mutex<Vec<ToolHandle>>>,
    _directory: tempfile::TempDir,
}

impl ShapeTools {
    fn new(points: &[SplinePoint2D], closed: bool) -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let assembly = build_fixture_assembly(
            &managed_editor_dir(),
            directory.path(),
            &[("ShapeToolFixture.cs", "public static class ShapeToolFixture {}")],
        );
        let mut terrain = Terrain2D::default();
        terrain
            .set_spline(
                spline(points, closed),
                SplineData::new(vec![ShapePointStyle::default(); points.len()]),
            )
            .unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let mut node =
            Node::new_with_dimension(&id, "Terrain", NodeDimension::D2).with_transform_2d(Default::default());
        node.components.insert("Terrain2D".into(), terrain.encode_component());
        let mut state = EditorState::default();
        state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        state.new_world_with_root("assets/shape.node", NodeDimension::D2);
        state.set_nodes(vec![node]);
        let shapes = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&shapes);
        let handles = Arc::new(Mutex::new(Vec::new()));
        let observed_handles = Arc::clone(&handles);
        let thread = SessionThread::spawn_services(move || {
            let (_, logs) = acacia_console::LogCollector::channel();
            let mut viewport = ViewportRenderer::new_without_gpu(256, 256);
            viewport.set_view_mode(ViewportViewMode::D2);
            viewport.frame_editor_camera_2d(Vec2::ZERO, Some(2.0));
            viewport.zoom_view(0.0);
            viewport.observe(move |view| {
                *observed.lock().unwrap() = view.tool_shapes().to_vec();
                *observed_handles.lock().unwrap() = view.tool_handles().to_vec();
            });
            EditorServices::new(EditorServiceInputs {
                session: std::rc::Rc::new(std::cell::RefCell::new(EditorSession::from_state(state))),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::new(),
                world_views: Some(acacia_editor_host::world_view::WorldViews {
                    viewport: Box::new(viewport),
                    asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                    game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                    thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                }),
                logs,
            })
            .map_err(Into::into)
        })
        .unwrap();
        let selected = id.clone();
        let installed = thread
            .handle()
            .with_services(move |services| {
                let document = CoreClrDeclarationProducer
                    .startup_declarations(Some(&assembly), None, &["acacia-terrain2d".to_owned()], &|_| Ok(()))
                    .unwrap();
                services
                    .install_extensions(LoadedEditorDeclarations::from_provider(
                        document,
                        ExtensionProvider::CoreClr,
                    ))
                    .unwrap();
                services.session().borrow_mut().select_node(&selected).is_success()
            })
            .expect("the session thread installs the shape tool");
        assert!(installed);
        let tools = Self {
            thread,
            node: id,
            shapes,
            handles,
            _directory: directory,
        };
        tools.clear_undo();
        tools
    }

    /// Run `job` against the live services on the session thread.
    fn with<T: Send + 'static>(&self, job: impl FnOnce(&std::rc::Rc<EditorServices>) -> T + Send + 'static) -> T {
        self.thread
            .handle()
            .with_services(job)
            .expect("the session thread answers")
    }

    fn clear_undo(&self) {
        let clear = self
            .thread
            .handle()
            .dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"));
        assert!(clear.is_success(), "{clear:?}");
    }

    fn activate(&self) {
        let (result, active) = self.with(|services| {
            let result = services.session().borrow_mut().activate_tool(TOOL);
            services.sync_active_tool();
            let active = services.session().borrow().active_tool().as_str().to_owned();
            (result, active)
        });
        assert!(result.is_success(), "{}", result.message);
        assert_eq!(active, TOOL);
        self.clear_undo();
    }

    fn terrain(&self) -> Terrain2D {
        let frame = self.thread.handle().read();
        let node = frame.snapshot.nodes.iter().find(|node| node.id == self.node).unwrap();
        Terrain2D::decode_component(&node.components["Terrain2D"]).unwrap()
    }

    fn points(&self) -> Vec<SplinePoint2D> {
        self.terrain().spline().points().to_vec()
    }

    fn styles(&self) -> Vec<ShapePointStyle> {
        self.terrain().point_styles().values().to_vec()
    }

    fn can_undo(&self) -> bool {
        self.thread.handle().read().snapshot.can_undo
    }

    fn undo(&self) -> bool {
        self.thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    }

    fn pointer(&self, phase: WorldPointerPhase, position: Vec2) {
        self.pointer_with_modifiers(phase, position, ToolModifiers::default());
    }

    fn pointer_with_modifiers(&self, phase: WorldPointerPhase, position: Vec2, modifiers: ToolModifiers) {
        self.with(move |services| {
            let view = services.render().viewport_tool_view();
            let clip = Mat4::from_cols_array(&view.view_projection) * position.extend(0.0).extend(1.0);
            let ndc = clip.truncate() / clip.w;
            let pixel = [(ndc.x + 1.0) * view.size[0] * 0.5, (1.0 - ndc.y) * view.size[1] * 0.5];
            services.world_pointer(WorldPointer {
                phase,
                button: "left",
                modifiers,
                position: pixel,
                buffer_position: pixel,
            });
        });
    }

    fn click(&self, position: Vec2) {
        self.pointer(WorldPointerPhase::Down, position);
        self.pointer(WorldPointerPhase::Up, position);
    }

    fn key(&self, name: &str) {
        let name = name.to_owned();
        assert!(self.with(move |services| { services.extension_tool_key(&name, true, ToolModifiers::default()) }));
    }
}

#[test]
fn dragging_a_point_moves_it_live_and_undoes_in_one_step() {
    let _turn = managed_session_turn();
    let before = square();
    let tools = ShapeTools::new(&before, true);
    tools.activate();
    tools.pointer(WorldPointerPhase::Down, before[0].position.to_glam());
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.5, -0.25));
    assert!(tools.points()[0].position.distance(Vector2::new(-0.5, -0.25)) < 0.0001);
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.25, -0.1));
    assert!(tools.points()[0].position.distance(Vector2::new(-0.25, -0.1)) < 0.0001);
    tools.pointer(WorldPointerPhase::Up, Vec2::new(-0.25, -0.1));
    assert!(tools.undo());
    assert_eq!(tools.points(), before);
    assert!(!tools.can_undo());
}

#[test]
fn clicking_the_outline_inserts_a_point_without_changing_the_shape() {
    let _turn = managed_session_turn();
    let mut before = square();
    before[0].mode = SplineTangentMode::Broken;
    before[0].out_tangent = Vector2::new(0.5, 0.5);
    before[1].mode = SplineTangentMode::Broken;
    before[1].in_tangent = Vector2::new(-0.5, 0.5);
    let tools = ShapeTools::new(&before, true);
    tools.activate();
    let original = spline(&before, true);
    // The middle of the first of four segments.
    tools.click(original.position_at(0.125).to_glam());
    let after = tools.points();
    assert_eq!(after.len(), before.len() + 1);
    let split = spline(&after, true);
    for index in 0..=20 {
        let t = index as f32 / 20.0;
        let expected = original.position_at(t / 4.0);
        // The first segment is now the first two of five, each half of it.
        let actual = if t <= 0.5 {
            split.position_at(t * 2.0 / 5.0)
        } else {
            split.position_at((1.0 + (t - 0.5) * 2.0) / 5.0)
        };
        assert!(
            expected.distance(actual) < 0.0001,
            "{index}: {expected:?} != {actual:?}"
        );
    }
    assert_eq!(tools.styles().len(), after.len());
    assert!(tools.undo());
    assert_eq!(tools.points(), before);
}

#[test]
fn delete_keeps_three_points_on_a_closed_shape() {
    let _turn = managed_session_turn();
    let tools = ShapeTools::new(&square(), true);
    tools.activate();
    tools.click(tools.points()[0].position.to_glam());
    tools.key("Delete");
    assert_eq!(tools.points().len(), 3);
    tools.click(tools.points()[0].position.to_glam());
    tools.key("Backspace");
    assert_eq!(tools.points().len(), 3);
}

#[test]
fn mode_keys_set_the_tangent_mode() {
    let _turn = managed_session_turn();
    let tools = ShapeTools::new(&square(), true);
    tools.activate();
    tools.click(tools.points()[0].position.to_glam());
    tools.key("Digit2");
    assert_eq!(tools.points()[0].mode, SplineTangentMode::Continuous);
    assert!(tools.points()[0].in_tangent.length() > 0.0);
    assert!(tools.points()[0].out_tangent.length() > 0.0);
    tools.key("Digit3");
    assert_eq!(tools.points()[0].mode, SplineTangentMode::Broken);
    tools.key("Digit1");
    assert_eq!(tools.points()[0].mode, SplineTangentMode::Linear);
    tools.key("Digit4");
    assert_eq!(tools.points()[0].mode, SplineTangentMode::Auto);
}

#[test]
fn escape_restores_the_points_of_a_drag() {
    let _turn = managed_session_turn();
    let before = square();
    let tools = ShapeTools::new(&before, true);
    tools.activate();
    tools.pointer(WorldPointerPhase::Down, before[0].position.to_glam());
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.5, -0.25));
    assert_ne!(tools.points(), before);
    let depth = tools.with(|services| {
        services.escape_world_view();
        services.sync_active_tool();
        services.session().borrow().operation_scope_depth()
    });
    assert_eq!(tools.points(), before);
    assert_eq!(depth, 0);
}

#[test]
fn create_closed_terrain2d_makes_a_square() {
    let _turn = managed_session_turn();
    let tools = ShapeTools::new(&square(), true);
    tools
        .with(|services| services.execute_extension_command("menu:Create/2D/Terrain 2D (Closed)"))
        .unwrap();
    {
        let frame = tools.thread.handle().read();
        let snapshot = &frame.snapshot;
        assert_eq!(snapshot.nodes.len(), 2);
        let created = snapshot.nodes.iter().find(|node| node.id != tools.node).unwrap();
        assert_eq!(created.dimension, NodeDimension::D2);
        let terrain = Terrain2D::decode_component(&created.components["Terrain2D"]).unwrap();
        assert!(terrain.spline().closed());
        let points = terrain.spline().points();
        assert_eq!(points.len(), 4);
        assert_eq!(terrain.point_styles().len(), 4);
        assert_eq!(points[0].position.y, points[1].position.y);
        assert_eq!(points[1].position.x, points[2].position.x);
        assert_eq!(points[2].position.y, points[3].position.y);
        assert_eq!(points[3].position.x, points[0].position.x);
        assert_ne!(points[0].position, points[2].position);
    }
    assert!(tools.undo());
    assert_eq!(tools.thread.handle().read().snapshot.nodes.len(), 1);
    assert!(!tools.can_undo());
}
