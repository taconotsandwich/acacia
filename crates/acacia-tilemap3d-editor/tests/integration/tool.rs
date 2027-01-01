use acacia_core::{AssetId, Quaternion, Vector3Int};
use acacia_editor_protocol::viewport::{
    ToolModifiers, ToolPointerButton, ToolPointerEvent, ToolPointerPhase, ToolResponse, ToolShape,
};
use std::cell::RefCell;
use std::rc::Rc;

use acacia_ecs::Transform3D;
use acacia_editor::host::EditorHost;
use acacia_editor::package::WorldTransform3DProvider;
use acacia_editor::session::EditorSession;
use acacia_editor::state::NodeDimension;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_node::TransformData3D;
use acacia_tilemap3d::{CellAxis, CellOrientation, TileData3D};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use glam::{IVec3, Mat4, Quat};
use serde_json::{Value, json};

use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::managed_editor::fixture::{MANAGED_TEST_LOCK, managed_editor_dir};
use acacia_editor_host::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
};
use acacia_editor_host::test_support::managed_editor::build_fixture_assembly;
use acacia_editor_host::test_support::world_view::TestWorldView;

const TOOL: &str = "acacia.tilemap3d.paint";

/// A double of the 3D renderer's world transform: the editor app links the
/// real one from that package's editor, which the host does not depend on.
/// It composes with the runtime's transform math, as the real one does.
const WORLD_TRANSFORM_3D: WorldTransform3DProvider = WorldTransform3DProvider {
    package: "acacia-rendering3d",
    compose: compose_3d,
    localize: localize_3d,
};

fn world_3d(chain: &[TransformData3D]) -> acacia_ecs::WorldTransform3D {
    let mut locals = chain.iter().map(|local| {
        Transform3D::identity()
            .with_local_position(local.position.into())
            .with_local_rotation(Quaternion::from_array(local.rotation))
            .with_local_scale(local.scale.into())
    });
    let mut global = locals.next().unwrap_or_else(Transform3D::identity).to_world();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    global
}

fn compose_3d(chain: &[TransformData3D]) -> TransformData3D {
    let global = world_3d(chain);
    TransformData3D {
        position: global.position().to_array(),
        rotation: global.rotation().to_array(),
        scale: global.scale().to_array(),
    }
}

fn localize_3d(parent: &[TransformData3D], pose: &TransformData3D) -> TransformData3D {
    let mut local = Transform3D::identity();
    local.set_world_pose(&world_3d(parent), &world_3d(std::slice::from_ref(pose)));
    TransformData3D {
        position: local.local_position().to_array(),
        rotation: local.local_rotation().to_array(),
        scale: local.local_scale().to_array(),
    }
}
const RESET_BRUSH: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap3D;
using Acacia.Engine.Tilemap3D;
public static class TilemapToolFixture {
    [OnCodeInitializing] public static void Initialize() {
        var brush = TilemapBrush.Current;
        brush.TileId = 7;
        brush.Mode = TilemapPaintMode.Paint;
        brush.AutoTileSet = -1;
        brush.AutoTileTerrain = -1;
        var transform = Tilemap3DTransform.Current;
        transform.Orientation = CellOrientation.Identity;
        transform.FloorAxis = CellAxis.PositiveY;
        transform.FloorLevel = 0;
    }
}
"#;

fn request(api: &str, arguments: Value) -> EditorHostRequest {
    serde_json::from_value(json!({"api": api, "arguments": arguments})).unwrap()
}

fn dispatch(session: &mut EditorSession, api: &str, arguments: Value) -> EditorHostResponse {
    let result = EditorHost::new().dispatch(session, request(api, arguments));
    assert!(result.is_success(), "{api}: {result:?}");
    result
}

struct TileTools {
    services: Rc<EditorServices>,
    node: String,
    project: std::path::PathBuf,
    _directory: tempfile::TempDir,
}

impl TileTools {
    fn new(existing_data: bool) -> Self {
        Self::configured(existing_data, true)
    }

    fn without_tilemap() -> Self {
        Self::configured(false, false)
    }

    fn configured(existing_data: bool, tilemap_enabled: bool) -> Self {
        Self::configured_with_source(existing_data, tilemap_enabled, RESET_BRUSH)
    }

    fn configured_with_source(existing_data: bool, tilemap_enabled: bool, source: &str) -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let assembly = build_fixture_assembly(&managed_editor_dir(), directory.path(), source);
        let project = directory.path().join("project");
        let (mut session, _) = EditorSession::create_project(&project, Some("sample-core".into())).unwrap();
        dispatch(
            &mut session,
            "Acacia.Project.EnginePackages.SetEnabled",
            json!({"enabled": if tilemap_enabled { vec!["acacia-tilemap3d", "acacia-ui"] } else { vec!["acacia-ui"] }}),
        );
        session.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        assert!(session.new_world(Some("assets/tiles.acacia".into())).is_success());
        let (result, node) = session.create_node_with_preset(
            "Tilemap",
            if tilemap_enabled { &["Tilemap3D"] } else { &[] },
            NodeDimension::D3,
        );
        assert!(result.is_success(), "{result:?}");
        let node = node.unwrap();
        if tilemap_enabled {
            let mesh = dispatch(&mut session, "Acacia.Editor.Session.Assets.WriteBytes", json!({
            "path": "assets/cube.mesh", "bytes": BASE64.encode(acacia_mesh::encode_mesh(&acacia_mesh::primitives::cube_mesh()).unwrap()), "undoLabel": "Create mesh"
        })).value.unwrap().as_str().unwrap().to_string();
            let material = dispatch(&mut session, "Acacia.Editor.Session.Assets.WriteBytes", json!({
            "path": "assets/material.acaciadata", "bytes": BASE64.encode(b"type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0, 1.0, 1.0, 1.0]\nalpha_mode = \"opaque\"\n"), "undoLabel": "Create material"
        })).value.unwrap().as_str().unwrap().to_string();
            let source = format!(
                "type = \"acacia.tilemap.tileset3d\"\n[[tiles]]\nid = 7\nname = \"Floor\"\n[[tiles.parts]]\nmesh = \"{}\"\nmaterial = \"{}\"\n",
                mesh, material
            );
            let tileset = dispatch(&mut session, "Acacia.Editor.Session.Assets.WriteBytes", json!({
            "path": "assets/tiles.acaciadata", "bytes": BASE64.encode(source.as_bytes()), "undoLabel": "Create tileset"
        })).value.unwrap().as_str().unwrap().to_string();
            Self::set(&mut session, &node, "Tileset", &tileset);
            if existing_data {
                let data = dispatch(&mut session, "Acacia.Editor.Session.Assets.WriteBytes", json!({
                "path": "assets/cells.acaciadata", "bytes": BASE64.encode(TileData3D::new().to_source().unwrap().as_bytes()), "undoLabel": "Create data"
            })).value.unwrap().as_str().unwrap().to_string();
                Self::set(&mut session, &node, "TileData", &data);
            }
        }
        assert!(session.save_world().is_success());
        assert!(session.select_node(&node).is_success());
        let (_, logs) = acacia_console::LogCollector::channel();
        let services = Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: Rc::new(RefCell::new(session)),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::new(),
                world_views: Some(acacia_editor_host::world_view::WorldViews {
                    viewport: Box::new(TestWorldView::new(256, 256)),
                    asset_preview: Box::new(TestWorldView::new(1, 1)),
                    game_view: Box::new(TestWorldView::new(1, 1)),
                    thumbnails: Box::new(TestWorldView::new(1, 1)),
                }),
                logs,
            })
            .unwrap(),
        );
        {
            let _scope = services.extension_scope();
            let packages = acacia_editor_host::project_packages::enabled_packages_for_project(&project).unwrap();
            let document = CoreClrDeclarationProducer
                .startup_declarations(Some(&assembly), None, &packages, &|_| Ok(()))
                .unwrap();
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    document,
                    ExtensionProvider::CoreClr,
                ))
                .unwrap();
        }
        assert!(services.session().borrow_mut().select_node(&node).is_success());
        if tilemap_enabled {
            let activated = services.session().borrow_mut().activate_tool(TOOL);
            assert!(
                activated.is_success(),
                "{activated:?}; tools={:?}",
                services.session().borrow().snapshot().tools
            );
            services.sync_active_tool();
            assert_eq!(
                services.session().borrow().active_tool().as_str(),
                TOOL,
                "{:?}",
                services.session().borrow().snapshot().console_entries
            );
        }
        dispatch(
            &mut services.session().borrow_mut(),
            "Acacia.Editor.Session.Undo.Clear",
            json!({}),
        );
        Self {
            services,
            node,
            project,
            _directory: directory,
        }
    }

    fn set(session: &mut EditorSession, node: &str, field: &str, id: &str) {
        let value = if id.is_empty() {
            json!({"kind": "Null"})
        } else {
            json!({"kind": "Value", "value": {"asset": id}})
        };
        dispatch(
            session,
            "Acacia.Editor.Session.Inspector.SetValue",
            json!({
                "node": node, "componentType": {"stableId": "acacia.tilemap.Tilemap3D", "displayName": "Tilemap 3D"},
                "path": field, "value": value
            }),
        );
    }

    fn data_id(&self) -> String {
        let snapshot = self.services.session().borrow().snapshot();
        let node = snapshot.nodes.iter().find(|node| node.id == self.node).unwrap();
        node.components["Tilemap3D"].as_table().unwrap()["TileData"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn data(&self) -> TileData3D {
        let id = self.data_id();
        let response = dispatch(
            &mut self.services.session().borrow_mut(),
            "Acacia.Editor.Session.Assets.ReadBytes",
            json!({"id": id}),
        );
        TileData3D::from_source(
            &String::from_utf8(BASE64.decode(response.value.unwrap().as_str().unwrap()).unwrap()).unwrap(),
        )
        .unwrap()
    }

    fn pointer(&self, phase: ToolPointerPhase, x: f32, button: ToolPointerButton) -> ToolResponse {
        self.pointer_ray(phase, [x, 10.0, 0.25], [0.0, -1.0, 0.0], button)
    }

    fn pointer_ray(
        &self,
        phase: ToolPointerPhase,
        origin: [f32; 3],
        direction: [f32; 3],
        button: ToolPointerButton,
    ) -> ToolResponse {
        self.pointer_input(&ToolPointerEvent {
            phase,
            button,
            modifiers: ToolModifiers::default(),
            position: [0.0; 2],
            ray_origin: origin,
            ray_direction: direction,
            view_projection: Mat4::IDENTITY.to_cols_array(),
            view_size: [256.0; 2],
        })
    }

    fn pointer_input(&self, pointer: &ToolPointerEvent) -> ToolResponse {
        let _scope = self.services.extension_scope();
        self.services.invoke_tool_pointer(TOOL, pointer).unwrap()
    }

    fn brush(&self, state: Option<Value>) -> Value {
        let _scope = self.services.extension_scope();
        let (api, arguments) = match state {
            Some(state) => (
                "Acacia.Editor.Session.TilemapBrush.SetState",
                json!({"dimension": "3d", "state": state}),
            ),
            None => (
                "Acacia.Editor.Session.TilemapBrush.GetState",
                json!({"dimension": "3d"}),
            ),
        };
        let result = self.services.dispatch(
            &EditorHost::new(),
            acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            },
            &request(api, arguments),
        );
        assert!(result.is_success(), "{result:?}");
        serde_json::to_value(result.value.unwrap()).unwrap()
    }

    fn history(&self, api: &str) {
        dispatch(&mut self.services.session().borrow_mut(), api, json!({}));
        let _scope = self.services.extension_scope();
        self.services.deliver_editor_events();
    }
}

impl Drop for TileTools {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

#[test]
fn paint_stroke_writes_on_release_and_undo_reloads_the_previous_cells() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 1.25, ToolPointerButton::Primary);
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools.pointer(ToolPointerPhase::Up, 1.25, ToolPointerButton::Primary);
    assert_eq!(tools.data().used_cell_count(), 2);
    tools.services.draw_extension_tool();
    assert_eq!(
        tools
            .services
            .extension_tool_shapes()
            .iter()
            .filter(|shape| matches!(shape, ToolShape::Mesh { .. }))
            .count(),
        2,
        "stroke ghosts remain until reimport reloads the tool"
    );
    assert_eq!(tools.data().get_tile(Vector3Int::ZERO).tile_id(), Some(7));
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools.pointer(ToolPointerPhase::Down, 2.25, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 2.25, ToolPointerButton::Primary);
    assert_eq!(tools.data().used_cell_count(), 1);
    assert_eq!(tools.data().get_tile(Vector3Int::new(2, 0, 0)).tile_id(), Some(7));
}

#[test]
fn missing_data_create_assign_and_paint_undo_together() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(false);
    tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary);
    assert_eq!(tools.data_id(), AssetId::NIL.to_string());
    tools.pointer(ToolPointerPhase::Up, 0.25, ToolPointerButton::Primary);
    let id = tools.data_id();
    let snapshot = tools.services.session().borrow().snapshot();
    let path = &snapshot.assets.iter().find(|asset| asset.id == id).unwrap().path;
    let file = tools.project.join(path);
    assert!(file.is_file());
    assert_eq!(tools.data().used_cell_count(), 1);
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data_id(), AssetId::NIL.to_string());
    assert!(!file.exists());
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools.history("Acacia.Editor.Session.Undo.Redo");
    assert_eq!(tools.data_id(), id);
    assert_eq!(
        tools.data().get_tile(Vector3Int::ZERO).orientation(),
        CellOrientation::IDENTITY
    );
}

#[test]
fn escape_and_deactivation_cancel_a_stroke_without_an_asset_write() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary);
    tools
        .services
        .extension_tool_key("Escape", true, ToolModifiers::default());
    tools.pointer(ToolPointerPhase::Up, 0.25, ToolPointerButton::Primary);
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary);
    tools.services.escape_world_view();
    tools.services.sync_active_tool();
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn brush_routes_share_typed_state_and_emit_only_real_change_notifications() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let recorder = acacia_editor_host::test_support::editor_events::Recorder::new(tools.services.session());
    tools
        .services
        .editor_events
        .connect(recorder.clone(), &tools.services.session().borrow());
    let _scope = tools.services.extension_scope();
    let route = |api: &str, arguments: Value| {
        tools.services.dispatch(
            &EditorHost::new(),
            acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            },
            &request(api, arguments),
        )
    };
    let state = json!({
        "tileId": 7,
        "mode": 1,
        "autoTileSet": 0,
        "autoTileTerrain": 1,
        "transform": {"orientation": 17, "floorAxis": 4, "floorLevel": -3}
    });
    let changed = route(
        "Acacia.Editor.Session.TilemapBrush.SetState",
        json!({"dimension": "3d", "state": state}),
    );
    assert!(changed.is_success(), "{changed:?}");
    assert_eq!(serde_json::to_value(changed.value.unwrap()).unwrap(), state);
    tools.services.deliver_editor_events();
    assert_eq!(
        recorder
            .take()
            .iter()
            .filter(|event| event.contains("tilemapBrushChanged"))
            .count(),
        1
    );
    assert!(
        route(
            "Acacia.Editor.Session.TilemapBrush.SetState",
            json!({"dimension": "3d", "state": state})
        )
        .is_success()
    );
    tools.services.deliver_editor_events();
    assert!(recorder.take().is_empty());
    let mut invalid = state.clone();
    invalid["transform"]["orientation"] = json!(24);
    assert!(
        !route(
            "Acacia.Editor.Session.TilemapBrush.SetState",
            json!({"dimension": "3d", "state": invalid})
        )
        .is_success()
    );
    tools.services.deliver_editor_events();
    assert!(recorder.take().is_empty());
    let observed = route(
        "Acacia.Editor.Session.TilemapBrush.GetState",
        json!({"dimension": "3d"}),
    );
    assert!(observed.is_success(), "{observed:?}");
    assert_eq!(serde_json::to_value(observed.value.unwrap()).unwrap(), state);
}

#[test]
fn clearing_existing_tile_data_uses_the_same_absent_reference_before_paint() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let previous = tools.data_id();
    TileTools::set(&mut tools.services.session().borrow_mut(), &tools.node, "TileData", "");
    {
        let _scope = tools.services.extension_scope();
        tools.services.deliver_editor_events();
    }
    tools.history("Acacia.Editor.Session.Undo.Clear");
    assert_eq!(tools.data_id(), "");
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 2.25, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 2.25, ToolPointerButton::Primary);
    assert_ne!(tools.data_id(), previous);
    assert_eq!(tools.data().get_tile(Vector3Int::new(2, 0, 0)).tile_id(), Some(7));
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data_id(), "");
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools
        .services
        .extension_tool_key("Escape", true, ToolModifiers::default());
    tools.history("Acacia.Editor.Session.Undo.Redo");
    assert_eq!(tools.data().used_cell_count(), 1);
}

#[test]
fn hit_face_paint_right_drag_erase_and_pick_share_the_committed_cells() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 0.25, ToolPointerButton::Primary);
    let mut brush = tools.brush(None);
    brush["transform"]["orientation"] = json!(17);
    tools.brush(Some(brush.clone()));
    tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 0.25, ToolPointerButton::Primary);
    assert_eq!(tools.data().used_cell_count(), 2);
    assert_eq!(
        tools.data().get_tile(Vector3Int::UP).orientation(),
        CellOrientation::new(17).unwrap()
    );
    brush["mode"] = json!(2);
    brush["transform"]["orientation"] = json!(5);
    tools.brush(Some(brush));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary),
        ToolResponse::Handled
    );
    let mut picked = tools.brush(None);
    assert_eq!(picked["tileId"], 7);
    assert_eq!(picked["transform"]["orientation"], 17);
    picked["mode"] = json!(0);
    tools.brush(Some(picked));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Secondary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 0.25, ToolPointerButton::Secondary);
    assert_eq!(tools.data().used_cell_count(), 2);
    tools.pointer(ToolPointerPhase::Up, 0.25, ToolPointerButton::Secondary);
    assert_eq!(tools.data().used_cell_count(), 1);
    assert_eq!(tools.data().get_tile(Vector3Int::ZERO).tile_id(), Some(7));
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data().used_cell_count(), 2);
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data().used_cell_count(), 1, "pick adds no undo entry");
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn transformed_rays_target_local_cells_and_the_selected_floor_axis() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let half = std::f64::consts::FRAC_PI_4;
    dispatch(
        &mut tools.services.session().borrow_mut(),
        "Acacia.Editor.Session.WorldNodes.SetTransform3D",
        json!({
            "node": tools.node,
            "transform": {"position": [10.0,20.0,30.0], "rotation": [0.0,0.0,half.sin(),half.cos()], "scale": [2.0,3.0,4.0]}
        }),
    );
    tools.history("Acacia.Editor.Session.Undo.Clear");
    for phase in [ToolPointerPhase::Down, ToolPointerPhase::Up] {
        tools.pointer_ray(phase, [-20.0, 20.5, 31.0], [1.0, 0.0, 0.0], ToolPointerButton::Primary);
    }
    assert_eq!(tools.data().get_tile(Vector3Int::ZERO).tile_id(), Some(7));
    let mut brush = tools.brush(None);
    brush["transform"]["floorAxis"] = json!(CellAxis::PositiveX as u8);
    brush["transform"]["floorLevel"] = json!(-2);
    tools.brush(Some(brush));
    for phase in [ToolPointerPhase::Down, ToolPointerPhase::Up] {
        tools.pointer_ray(phase, [9.25, 40.0, 39.0], [0.0, -1.0, 0.0], ToolPointerButton::Primary);
    }
    assert_eq!(tools.data().get_tile(Vector3Int::new(-2, 0, 2)).tile_id(), Some(7));
    assert_eq!(tools.data().used_cell_count(), 2);
}

const REENTRANT_BRUSH: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap3D;
using Acacia.Editor.World;
using Acacia.Engine.Tilemap3D;
public static class ReentrantBrushFixture {
    [OnCodeInitializing] public static void Initialize() {
        var brush = TilemapBrush.Current;
        brush.TileId = 7;
        brush.Mode = TilemapPaintMode.Paint;
        brush.AutoTileSet = -1;
        brush.AutoTileTerrain = -1;
        var transform = Tilemap3DTransform.Current;
        transform.Orientation = CellOrientation.Identity;
        transform.FloorAxis = CellAxis.PositiveY;
        transform.FloorLevel = 0;
        brush.Changed += OnBrushChanged;
    }
    [OnCodeDeinitializing] public static void Deinitialize() {
        TilemapBrush.Current.Changed -= OnBrushChanged;
    }
    private static void OnBrushChanged() {
        if (TilemapBrush.Current.TileId != 42) return;
        var selected = Selection.Nodes;
        if (selected.Count != 1)
            throw new System.InvalidOperationException($"expected 1 selected node, got {selected.Count}");
        WorldNodes.Rename(selected[0], "BrushObserved_" + selected[0].Value);
    }
}
"#;

#[test]
fn brush_managed_route_reads_selection_without_session_borrow_and_fails_with_state_error_when_unloaded() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    {
        let tools = TileTools::configured_with_source(true, true, REENTRANT_BRUSH);
        let state = json!({
            "tileId": 42,
            "mode": 0,
            "autoTileSet": -1,
            "autoTileTerrain": -1,
            "transform": {"orientation": 0, "floorAxis": 0, "floorLevel": 0}
        });
        let updated = tools.brush(Some(state.clone()));
        assert_eq!(updated, state);
        let snapshot = tools.services.session().borrow().snapshot();
        let node = snapshot.nodes.iter().find(|node| node.id == tools.node).unwrap();
        assert_eq!(node.name, format!("BrushObserved_{}", tools.node));
    }

    let without = TileTools::without_tilemap();
    let _scope = without.services.extension_scope();
    let response = without.services.dispatch(
        &EditorHost::new(),
        acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        &request(
            "Acacia.Editor.Session.TilemapBrush.GetState",
            json!({"dimension": "3d"}),
        ),
    );
    let error = response.error.expect("disabled tilemap brush handler must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("tilemap brush"), "{}", error.message);
    assert!(error.message.contains("does not serve the route"), "{}", error.message);
    assert!(!error.message.to_ascii_lowercase().contains("unknown route"));
}

#[test]
fn brush_get_state_does_not_run_validators_while_set_state_updates_open_window() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let scratch = tempfile::tempdir().unwrap();
    let validators_log = scratch.path().join("validators.txt");
    let escaped = serde_json::to_string(&validators_log.display().to_string()).unwrap();
    let source = format!(
        r#"
using System;
using System.Globalization;
using Acacia.Editor;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap3D;
using Acacia.Editor.Windows;
using Acacia.Engine.Tilemap3D;

[EditorWindow("brush-monitor")]
public sealed class BrushMonitorWindow : EditorWindow {{
    internal static BrushMonitorWindow? Current;
    protected override void OnEnable() => Current = this;
    internal void ShowTile(int tileId) {{
        Title = "Brush " + tileId.ToString(CultureInfo.InvariantCulture);
        Repaint();
    }}
}}

public static class BrushRefreshFixture {{
    [OnCodeInitializing]
    public static void Initialize() {{
        var brush = TilemapBrush.Current;
        brush.TileId = 7;
        brush.Mode = TilemapPaintMode.Paint;
        brush.AutoTileSet = -1;
        brush.AutoTileTerrain = -1;
        var transform = Tilemap3DTransform.Current;
        transform.Orientation = CellOrientation.Identity;
        transform.FloorAxis = CellAxis.PositiveY;
        transform.FloorLevel = 0;
        brush.Changed += OnBrushChanged;
    }}

    [OnCodeDeinitializing]
    public static void Deinitialize() {{
        TilemapBrush.Current.Changed -= OnBrushChanged;
    }}

    private static void OnBrushChanged() => BrushMonitorWindow.Current?.ShowTile(TilemapBrush.Current.TileId);

    [MenuItem("Fixture/BrushValidate", Validate = true)]
    private static bool ValidateBrush() {{
        System.IO.File.AppendAllText({escaped}, "v\n");
        return true;
    }}

    [MenuItem("Fixture/BrushValidate")]
    private static void RunBrush() {{}}
}}
"#
    );
    let tools = TileTools::configured_with_source(true, true, &source);
    let validator_reads = || {
        std::fs::read_to_string(&validators_log)
            .unwrap_or_default()
            .lines()
            .count()
    };
    {
        let _scope = tools.services.extension_scope();
        tools.services.dock().borrow_mut().open_or_select_panel("brush-monitor");
        tools.services.sync_extension_windows();
        tools.services.deliver_editor_events();
    }

    let reads_before = validator_reads();
    let repaints_before = tools
        .services
        .extension_window_content("brush-monitor")
        .unwrap()
        .repaints;

    let initial = tools.brush(None);
    assert_eq!(initial["tileId"], 7);
    {
        let _scope = tools.services.extension_scope();
        tools.services.deliver_editor_events();
    }
    assert_eq!(
        validator_reads(),
        reads_before,
        "TilemapBrush.GetState must not trigger menu validators"
    );
    assert_eq!(
        tools
            .services
            .extension_window_content("brush-monitor")
            .unwrap()
            .repaints,
        repaints_before,
        "TilemapBrush.GetState must not repaint open windows"
    );

    let next = json!({
        "tileId": 19,
        "mode": 0,
        "autoTileSet": -1,
        "autoTileTerrain": -1,
        "transform": {"orientation": 0, "floorAxis": 0, "floorLevel": 0}
    });
    assert_eq!(tools.brush(Some(next.clone())), next);
    {
        let _scope = tools.services.extension_scope();
        tools.services.deliver_editor_events();
    }
    let window = tools.services.extension_window_content("brush-monitor").unwrap();
    assert_eq!(window.title, "Brush 19");
    assert_eq!(window.repaints, repaints_before + 1);
}

#[path = "tool/auto_tile.rs"]
mod auto_tile;

#[path = "tool/boxes.rs"]
mod boxes;

#[path = "tool/creation.rs"]
mod creation;

#[path = "tool/tileset_from_model.rs"]
mod tileset_from_model;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(WORLD_TRANSFORM_3D);
    tileset_from_model::register(registry);
}
