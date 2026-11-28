use std::cell::RefCell;
use std::rc::Rc;

use acacia_ecs::LocalTransform2D;
use acacia_editor::package::{WORLD_TRANSFORMS_2D, WorldTransform2DProvider};
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_node::{NodeComponent, TransformData2D};
use acacia_terrain::terrain2d::{ShapePoint, ShapeTangentMode, Terrain2D, outline};
use glam::{Mat4, Vec2};

use crate::editor_services::{EditorServiceInputs, EditorServices};
use crate::managed_editor::tests::declaration_differential::{
    MANAGED_TEST_LOCK, build_fixture_assembly, managed_editor_dir,
};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    ToolModifiers,
};
use crate::test_world_view::TestWorldView;
use crate::viewport_contract::ViewportViewMode;
use crate::viewport_input::{WorldPointer, WorldPointerPhase};
use crate::world_view::WorldView as _;

#[path = "terrain2d_edges.rs"]
mod edges;

const TOOL: &str = "acacia.terrain2d.shape";

/// A double of the 2D renderer's world transform: the editor app links the
/// real one from that package's editor, which the host does not depend on.
/// It composes with the runtime's transform math, as the real one does.
#[linkme::distributed_slice(WORLD_TRANSFORMS_2D)]
static WORLD_TRANSFORM_2D: WorldTransform2DProvider = WorldTransform2DProvider {
    package: "acacia-rendering2d",
    compose: compose_2d,
};

fn compose_2d(chain: &[TransformData2D]) -> TransformData2D {
    let mut locals = chain.iter().map(|local| LocalTransform2D {
        position: local.position.into(),
        rotation: local.rotation,
        scale: local.scale.into(),
    });
    let mut global = locals
        .next()
        .expect("the chain holds the target")
        .to_global();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    TransformData2D {
        position: global.position.to_array(),
        rotation: global.rotation,
        scale: global.scale.to_array(),
    }
}

fn square() -> Vec<ShapePoint> {
    [(-0.75, -0.75), (0.75, -0.75), (0.75, 0.75), (-0.75, 0.75)]
        .map(|(x, y)| ShapePoint::linear(Vec2::new(x, y)))
        .to_vec()
}

struct ShapeTools {
    services: Rc<EditorServices>,
    node: String,
    _directory: tempfile::TempDir,
}

impl ShapeTools {
    fn new(points: &[ShapePoint], open: bool) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let assembly = build_fixture_assembly(
            &managed_editor_dir(),
            directory.path(),
            "public static class ShapeToolFixture {}",
        );
        let mut terrain = Terrain2D::default();
        terrain.is_open_ended = open;
        terrain.set_points(points).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let mut node = Node::new_with_dimension(&id, "Terrain", NodeDimension::D2)
            .with_transform_2d(Default::default());
        node.components
            .insert("Terrain2D".into(), terrain.encode_component());
        let mut state = EditorState::default();
        state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        state.new_world_with_root("assets/shape.node", NodeDimension::D2);
        state.set_nodes(vec![node]);
        let session = EditorSession::from_state(state);
        let (_, logs) = acacia_console::LogCollector::channel();
        let mut viewport = TestWorldView::new(256, 256);
        viewport.set_view_mode(ViewportViewMode::D2);
        viewport.pointer_ray =
            Some(|x, y| ([x / 128.0 - 1.0, 1.0 - y / 128.0, 1.0], [0.0, 0.0, -1.0]));
        let services = Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: Rc::new(RefCell::new(session)),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::new(),
                world_views: Some(crate::world_view::WorldViews {
                    viewport: Box::new(viewport),
                    asset_preview: Box::new(TestWorldView::new(1, 1)),
                    game_view: Box::new(TestWorldView::new(1, 1)),
                    thumbnails: Box::new(TestWorldView::new(1, 1)),
                }),
                logs,
            })
            .unwrap(),
        );
        let document = CoreClrDeclarationProducer
            .startup_declarations(
                Some(&assembly),
                None,
                &["acacia-terrain2d".to_owned()],
                &|_| Ok(()),
            )
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
        assert!(
            services
                .session()
                .borrow_mut()
                .select_node(&id)
                .is_success()
        );
        let clear = acacia_editor::host::EditorHost::new().dispatch(
            &mut services.session().borrow_mut(),
            acacia_editor_protocol::EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Clear"),
        );
        assert!(clear.is_success(), "{clear:?}");
        Self {
            services,
            node: id,
            _directory: directory,
        }
    }

    fn activate(&self) {
        let result = self.services.session().borrow_mut().activate_tool(TOOL);
        assert!(result.is_success(), "{}", result.message);
        self.services.sync_active_tool();
        assert_eq!(
            self.services.session().borrow().active_tool().as_str(),
            TOOL
        );
        let clear = acacia_editor::host::EditorHost::new().dispatch(
            &mut self.services.session().borrow_mut(),
            acacia_editor_protocol::EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Clear"),
        );
        assert!(clear.is_success(), "{clear:?}");
    }

    fn points(&self) -> Vec<ShapePoint> {
        let snapshot = self.services.session().borrow().snapshot();
        let node = snapshot
            .nodes
            .iter()
            .find(|node| node.id == self.node)
            .unwrap();
        Terrain2D::decode_component(&node.components["Terrain2D"])
            .unwrap()
            .points()
            .to_vec()
    }

    fn pointer(&self, phase: WorldPointerPhase, position: Vec2) {
        self.pointer_with_modifiers(phase, position, ToolModifiers::default());
    }

    fn pointer_with_modifiers(
        &self,
        phase: WorldPointerPhase,
        position: Vec2,
        modifiers: ToolModifiers,
    ) {
        let view = self.services.render().viewport_tool_view();
        let clip = Mat4::from_cols_array(&view.view_projection) * position.extend(0.0).extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let pixel = [
            (ndc.x + 1.0) * view.size[0] * 0.5,
            (1.0 - ndc.y) * view.size[1] * 0.5,
        ];
        self.services.world_pointer(WorldPointer {
            phase,
            button: "left",
            modifiers,
            position: pixel,
            buffer_position: pixel,
        });
    }

    fn click(&self, position: Vec2) {
        self.pointer(WorldPointerPhase::Down, position);
        self.pointer(WorldPointerPhase::Up, position);
    }

    fn key(&self, name: &str) {
        assert!(
            self.services
                .extension_tool_key(name, true, ToolModifiers::default())
        );
    }
}

impl Drop for ShapeTools {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

#[test]
fn dragging_a_point_moves_it_live_and_undoes_in_one_step() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let before = square();
    let tools = ShapeTools::new(&before, false);
    tools.activate();
    tools.pointer(WorldPointerPhase::Down, before[0].position);
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.5, -0.25));
    assert!(tools.points()[0].position.distance(Vec2::new(-0.5, -0.25)) < 0.0001);
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.25, -0.1));
    assert!(tools.points()[0].position.distance(Vec2::new(-0.25, -0.1)) < 0.0001);
    tools.pointer(WorldPointerPhase::Up, Vec2::new(-0.25, -0.1));
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.points(), before);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn clicking_the_outline_inserts_a_point_without_changing_the_shape() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut before = square();
    before[0].mode = ShapeTangentMode::Broken;
    before[0].right_tangent = Vec2::new(0.5, 0.5);
    before[1].mode = ShapeTangentMode::Broken;
    before[1].left_tangent = Vec2::new(-0.5, 0.5);
    let tools = ShapeTools::new(&before, false);
    tools.activate();
    tools.click(outline::evaluate(&before, false, 0, 0.5).unwrap());
    let after = tools.points();
    assert_eq!(after.len(), before.len() + 1);
    for index in 0..=20 {
        let t = index as f32 / 20.0;
        let expected = outline::evaluate(&before, false, 0, t).unwrap();
        let actual = if t <= 0.5 {
            outline::evaluate(&after, false, 0, t * 2.0)
        } else {
            outline::evaluate(&after, false, 1, (t - 0.5) * 2.0)
        }
        .unwrap();
        assert!(
            expected.distance(actual) < 0.0001,
            "{index}: {expected:?} != {actual:?}"
        );
    }
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.points(), before);
}

#[test]
fn delete_keeps_three_points_on_a_closed_shape() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = ShapeTools::new(&square(), false);
    tools.activate();
    tools.click(tools.points()[0].position);
    tools.key("Delete");
    assert_eq!(tools.points().len(), 3);
    tools.click(tools.points()[0].position);
    tools.key("Backspace");
    assert_eq!(tools.points().len(), 3);
}

#[test]
fn mode_keys_set_the_tangent_mode() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = ShapeTools::new(&square(), false);
    tools.activate();
    tools.click(tools.points()[0].position);
    tools.key("Digit2");
    assert_eq!(tools.points()[0].mode, ShapeTangentMode::Continuous);
    assert!(tools.points()[0].left_tangent.length() > 0.0);
    assert!(tools.points()[0].right_tangent.length() > 0.0);
    tools.key("Digit3");
    assert_eq!(tools.points()[0].mode, ShapeTangentMode::Broken);
    tools.key("Digit1");
    assert_eq!(tools.points()[0].mode, ShapeTangentMode::Linear);
}

#[test]
fn escape_restores_the_points_of_a_drag() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let before = square();
    let tools = ShapeTools::new(&before, false);
    tools.activate();
    tools.pointer(WorldPointerPhase::Down, before[0].position);
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.5, -0.25));
    assert_ne!(tools.points(), before);
    tools.services.escape_world_view();
    tools.services.sync_active_tool();
    assert_eq!(tools.points(), before);
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 0);
}

#[test]
fn create_closed_terrain2d_makes_a_square() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = ShapeTools::new(&square(), false);
    tools
        .services
        .execute_extension_command("menu:Create/2D/Terrain 2D (Closed)")
        .unwrap();
    {
        let session = tools.services.session().borrow();
        let snapshot = session.snapshot();
        assert_eq!(snapshot.nodes.len(), 2);
        let created = snapshot
            .nodes
            .iter()
            .find(|node| node.id != tools.node)
            .unwrap();
        assert_eq!(created.dimension, NodeDimension::D2);
        let terrain = Terrain2D::decode_component(&created.components["Terrain2D"]).unwrap();
        assert!(!terrain.is_open_ended);
        let points = terrain.points();
        assert_eq!(points.len(), 4);
        assert_eq!(points[0].position.y, points[1].position.y);
        assert_eq!(points[1].position.x, points[2].position.x);
        assert_eq!(points[2].position.y, points[3].position.y);
        assert_eq!(points[3].position.x, points[0].position.x);
        assert_ne!(points[0].position, points[2].position);
    }
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.services.session().borrow().snapshot().nodes.len(), 1);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}
