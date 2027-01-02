use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Vector2Int};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::io::Cursor;
use std::rc::Rc;

use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_editor::host::EditorHost;
use acacia_editor::package::WorldTransform2DProvider;
use acacia_editor::session::EditorSession;
use acacia_editor::state::NodeDimension;
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::managed_editor::fixture::{MANAGED_TEST_LOCK, managed_editor_dir};
use acacia_editor_host::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
};
use acacia_editor_host::test_support::managed_editor::build_fixture_assembly;
use acacia_editor_host::test_support::world_view::TestWorldView;
use acacia_editor_protocol::viewport::{
    ToolModifiers, ToolPointerButton, ToolPointerEvent, ToolPointerPhase, ToolResponse, ToolShape,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};
use acacia_node::TransformData2D;
use acacia_tilemap::TileData2D;
use acacia_tilemap_core::engine::{GridKind, GridLayout, Stagger};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use glam::{IVec2, Mat4, Vec2};
use serde_json::{Value, json};

const TOOL: &str = "acacia.tilemap2d.paint";
const CREATE: &str = "menu:Create/2D/Tilemap 2D";

const WORLD_TRANSFORM_2D: WorldTransform2DProvider = WorldTransform2DProvider {
    package: "acacia-rendering2d",
    compose: compose_2d,
    localize: localize_2d,
};

fn world_2d(chain: &[TransformData2D]) -> WorldTransform2D {
    let mut locals = chain.iter().map(|local| {
        Transform2D::identity()
            .with_local_position(local.position.into())
            .with_local_rotation(local.rotation)
            .with_local_scale(local.scale.into())
    });
    let mut global = locals.next().unwrap_or_else(Transform2D::identity).to_world();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    global
}

fn compose_2d(chain: &[TransformData2D]) -> TransformData2D {
    let global = world_2d(chain);
    TransformData2D {
        position: global.position().to_array(),
        rotation: global.rotation(),
        scale: global.scale().to_array(),
    }
}

fn localize_2d(parent: &[TransformData2D], pose: &TransformData2D) -> TransformData2D {
    let mut local = Transform2D::identity();
    local.set_world_pose(&world_2d(parent), &world_2d(std::slice::from_ref(pose)));
    TransformData2D {
        position: local.local_position().to_array(),
        rotation: local.local_rotation(),
        scale: local.local_scale().to_array(),
    }
}

const RESET_BRUSH: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap2D;
public static class Tilemap2DToolFixture {
    [OnCodeInitializing] public static void Initialize() {
        var brush = TilemapBrush.Current;
        brush.TileId = 0;
        brush.Mode = TilemapPaintMode.Paint;
        brush.AutoTileSet = -1;
        brush.AutoTileTerrain = -1;
        var transform = Tilemap2DTransform.Current;
        transform.FlipHorizontal = false;
        transform.FlipVertical = false;
        transform.FlipDiagonal = false;
        transform.Tint = 0;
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

fn tileset_png_bytes() -> Vec<u8> {
    let mut image = image::RgbaImage::new(64, 32);
    for (x, _, pixel) in image.enumerate_pixels_mut() {
        *pixel = if x < 32 {
            image::Rgba([40, 180, 60, 255])
        } else {
            image::Rgba([140, 140, 160, 255])
        };
    }
    let mut buffer = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

struct TileTools2D {
    services: Rc<EditorServices>,
    node: String,
    tileset_id: String,
    project: std::path::PathBuf,
    _directory: tempfile::TempDir,
}

impl TileTools2D {
    fn new(existing_data: bool) -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let assembly = build_fixture_assembly(&managed_editor_dir(), directory.path(), RESET_BRUSH);
        let project = directory.path().join("project");
        let (mut session, _) = EditorSession::create_project(&project, Some("sample-core".into())).unwrap();
        dispatch(
            &mut session,
            "Acacia.Project.EnginePackages.SetEnabled",
            json!({"enabled": ["acacia-tilemap", "acacia-ui"]}),
        );
        session.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        assert!(session.new_world(Some("assets/tiles.acacia".into())).is_success());
        let (result, node) = session.create_node_with_preset("Tilemap", &["Tilemap2D"], NodeDimension::D2);
        assert!(result.is_success(), "{result:?}");
        let node = node.unwrap();
        dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/terrain.png",
                "bytes": BASE64.encode(tileset_png_bytes()),
                "undoLabel": "Create tileset image"
            }),
        );
        dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/terrain.tilesetimport",
                "bytes": BASE64.encode(
                    b"[tileset]\nmode = \"grid\"\ncell_size = [32, 32]\nname_prefix = \"terrain\"\n"
                ),
                "undoLabel": "Create tileset"
            }),
        );
        let tileset_id = session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.kind == "acacia.tilemap.tileset")
            .expect("tileset importer must publish an acacia.tilemap.tileset subasset")
            .id
            .clone();
        Self::set_field(
            &mut session,
            &node,
            "Tileset",
            json!({"kind": "Value", "value": {"asset": tileset_id}}),
        );
        if existing_data {
            let empty_bytes = acacia_tilemap::engine::tilemap2d::tile_data_2d_to_bytes(&TileData2D::default()).unwrap();
            let data = dispatch(
                &mut session,
                "Acacia.Editor.Session.Assets.WriteBytes",
                json!({
                    "path": "assets/cells.tile-data",
                    "bytes": BASE64.encode(empty_bytes),
                    "undoLabel": "Create data"
                }),
            )
            .value
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
            Self::set_field(
                &mut session,
                &node,
                "TileData",
                json!({"kind": "Value", "value": {"asset": data}}),
            );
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
        dispatch(
            &mut services.session().borrow_mut(),
            "Acacia.Editor.Session.Undo.Clear",
            json!({}),
        );
        Self {
            services,
            node,
            tileset_id,
            project,
            _directory: directory,
        }
    }

    fn set_field(session: &mut EditorSession, node: &str, field: &str, value: Value) {
        dispatch(
            session,
            "Acacia.Editor.Session.Inspector.SetValue",
            json!({
                "node": node,
                "componentType": {"stableId": "acacia.render2d.Tilemap2D", "displayName": "Tilemap 2D"},
                "path": field,
                "value": value
            }),
        );
    }

    fn data_id(&self) -> String {
        let snapshot = self.services.session().borrow().snapshot();
        let node = snapshot.nodes.iter().find(|node| node.id == self.node).unwrap();
        node.components["Tilemap2D"].as_table().unwrap()["TileData"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn data(&self) -> TileData2D {
        let id = self.data_id();
        let response = dispatch(
            &mut self.services.session().borrow_mut(),
            "Acacia.Editor.Session.Assets.ReadBytes",
            json!({"id": id}),
        );
        let raw = BASE64.decode(response.value.unwrap().as_str().unwrap()).unwrap();
        acacia_tilemap::engine::tilemap2d::tile_data_2d_from_bytes(&raw).unwrap()
    }

    fn pointer(&self, phase: ToolPointerPhase, x: f32, y: f32, button: ToolPointerButton) -> ToolResponse {
        let _scope = self.services.extension_scope();
        self.services
            .invoke_tool_pointer(
                TOOL,
                &ToolPointerEvent {
                    phase,
                    button,
                    modifiers: ToolModifiers::default(),
                    position: [0.0; 2],
                    ray_origin: [x, y, 5.0],
                    ray_direction: [0.0, 0.0, -1.0],
                    view_projection: Mat4::IDENTITY.to_cols_array(),
                    view_size: [256.0; 2],
                },
            )
            .unwrap()
    }

    fn brush(&self, state: Option<Value>) -> Value {
        let _scope = self.services.extension_scope();
        let (api, arguments) = match state {
            Some(state) => (
                "Acacia.Editor.Session.TilemapBrush.SetState",
                json!({"dimension": "2d", "state": state}),
            ),
            None => (
                "Acacia.Editor.Session.TilemapBrush.GetState",
                json!({"dimension": "2d"}),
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

impl Drop for TileTools2D {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

#[test]
fn paint_stroke_writes_flips_and_tint_on_release_and_undo_reloads() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);

    let tiles_response = dispatch(
        &mut tools.services.session().borrow_mut(),
        acacia_tilemap_editor::routes::api::EDITOR_SESSION_TILESET_GET_TILES,
        json!({"dimension": "2d", "id": tools.tileset_id}),
    );
    let tiles_payload: Value = serde_json::from_str(tiles_response.value.unwrap().as_str().unwrap()).unwrap();
    let tiles = tiles_payload["tiles"].as_array().unwrap();
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0]["name"], json!("terrain_0"));
    assert_ne!(tiles[0]["preview"], json!(AssetId::NIL.to_string()));
    assert_eq!(tiles[1]["name"], json!("terrain_1"));
    assert_ne!(tiles[1]["preview"], json!(AssetId::NIL.to_string()));

    let mut state = tools.brush(None);
    state["transform"]["flipHorizontal"] = json!(true);
    state["transform"]["flipDiagonal"] = json!(true);
    state["transform"]["tint"] = json!(12);
    tools.brush(Some(state));

    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 0.42, 0.10, ToolPointerButton::Primary);
    assert!(tools.data().cell_bounds().is_empty());
    assert!(!tools.services.session().borrow().snapshot().can_undo);

    tools.pointer(ToolPointerPhase::Up, 0.42, 0.10, ToolPointerButton::Primary);
    let data = tools.data();
    for cell in [IVec2::new(0, 0), IVec2::new(1, 0)] {
        let written = data.get_tile(cell.to_script());
        assert_eq!(written.tile_id(), Some(0));
        assert!(written.flip_horizontal());
        assert!(!written.flip_vertical());
        assert!(written.flip_diagonal());
        assert_eq!(written.tint(), 12);
    }

    tools.services.draw_extension_tool();
    assert_eq!(
        tools
            .services
            .extension_tool_shapes()
            .iter()
            .filter(|shape| matches!(shape, ToolShape::Triangle { .. }))
            .count(),
        4,
        "committed preview draws two quads until reload"
    );

    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert!(tools.data().cell_bounds().is_empty());
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn missing_data_create_assign_and_paint_undo_together() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(false);
    tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary);
    assert_eq!(tools.data_id(), AssetId::NIL.to_string());
    tools.pointer(ToolPointerPhase::Up, 0.10, 0.10, ToolPointerButton::Primary);
    let id = tools.data_id();
    let snapshot = tools.services.session().borrow().snapshot();
    let path = &snapshot.assets.iter().find(|asset| asset.id == id).unwrap().path;
    assert!(path.ends_with(".tile-data"), "expected .tile-data path, got {path}");
    let file = tools.project.join(path);
    assert!(file.is_file());
    assert_eq!(tools.data().get_tile(Vector2Int::ZERO).tile_id(), Some(0));

    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data_id(), AssetId::NIL.to_string());
    assert!(!file.exists());
    assert!(!tools.services.session().borrow().snapshot().can_undo);

    tools.history("Acacia.Editor.Session.Undo.Redo");
    assert_eq!(tools.data_id(), id);
    assert_eq!(tools.data().get_tile(Vector2Int::ZERO).tile_id(), Some(0));
}

#[test]
fn escape_and_deactivation_cancel_stroke_without_write() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);
    tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary);
    tools
        .services
        .extension_tool_key("Escape", true, ToolModifiers::default());
    tools.pointer(ToolPointerPhase::Up, 0.10, 0.10, ToolPointerButton::Primary);
    assert!(tools.data().cell_bounds().is_empty());
    assert!(!tools.services.session().borrow().snapshot().can_undo);

    tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary);
    tools.services.escape_world_view();
    tools.services.sync_active_tool();
    assert!(tools.data().cell_bounds().is_empty());
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn brush_routes_share_2d_transform_state_and_emit_only_real_change_notifications() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);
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
        "tileId": 1,
        "mode": 1,
        "autoTileSet": 0,
        "autoTileTerrain": 1,
        "transform": {"flipHorizontal": true, "flipVertical": true, "flipDiagonal": false, "tint": 33}
    });
    let changed = route(
        "Acacia.Editor.Session.TilemapBrush.SetState",
        json!({"dimension": "2d", "state": state}),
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
            json!({"dimension": "2d", "state": state})
        )
        .is_success()
    );
    tools.services.deliver_editor_events();
    assert!(recorder.take().is_empty());

    let mut invalid = state.clone();
    invalid["transform"]["tint"] = json!(256);
    assert!(
        !route(
            "Acacia.Editor.Session.TilemapBrush.SetState",
            json!({"dimension": "2d", "state": invalid})
        )
        .is_success()
    );
    tools.services.deliver_editor_events();
    assert!(recorder.take().is_empty());
    let observed = route(
        "Acacia.Editor.Session.TilemapBrush.GetState",
        json!({"dimension": "2d"}),
    );
    assert!(observed.is_success(), "{observed:?}");
    assert_eq!(serde_json::to_value(observed.value.unwrap()).unwrap(), state);
}

#[test]
fn right_drag_erase_and_pick_restore_tile_flips_and_tint() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);
    let mut state = tools.brush(None);
    state["tileId"] = json!(1);
    state["transform"]["flipHorizontal"] = json!(true);
    state["transform"]["flipVertical"] = json!(true);
    state["transform"]["tint"] = json!(23);
    tools.brush(Some(state.clone()));

    tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 0.10, 0.10, ToolPointerButton::Primary);

    state["tileId"] = json!(0);
    state["mode"] = json!(2);
    state["transform"]["flipHorizontal"] = json!(false);
    state["transform"]["flipVertical"] = json!(false);
    state["transform"]["tint"] = json!(0);
    tools.brush(Some(state));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary),
        ToolResponse::Handled
    );
    let mut picked = tools.brush(None);
    assert_eq!(picked["tileId"], 1);
    assert_eq!(picked["transform"]["flipHorizontal"], true);
    assert_eq!(picked["transform"]["flipVertical"], true);
    assert_eq!(picked["transform"]["flipDiagonal"], false);
    assert_eq!(picked["transform"]["tint"], 23);

    picked["mode"] = json!(0);
    tools.brush(Some(picked));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Secondary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 0.10, 0.10, ToolPointerButton::Secondary);
    assert!(tools.data().get_tile(Vector2Int::ZERO).is_empty());

    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data().get_tile(Vector2Int::ZERO).tile_id(), Some(1));
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert!(
        tools.data().get_tile(Vector2Int::ZERO).is_empty(),
        "pick adds no undo entry"
    );
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn box_fill_box_erase_and_bounded_preview_over_64_cells() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);
    let mut state = tools.brush(None);
    state["mode"] = json!(3);
    tools.brush(Some(state.clone()));

    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 0.74, 0.42, ToolPointerButton::Primary);
    assert!(tools.data().cell_bounds().is_empty());
    tools.pointer(ToolPointerPhase::Up, 0.74, 0.42, ToolPointerButton::Primary);
    let filled = tools.data();
    for y in 0..=1 {
        for x in 0..=2 {
            assert_eq!(filled.get_tile(Vector2Int::new(x, y)).tile_id(), Some(0));
        }
    }

    state["mode"] = json!(4);
    tools.brush(Some(state.clone()));
    tools.pointer(ToolPointerPhase::Down, 0.42, 0.10, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Drag, 0.74, 0.42, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 0.74, 0.42, ToolPointerButton::Primary);
    let erased = tools.data();
    assert_eq!(erased.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(0));
    assert_eq!(erased.get_tile(Vector2Int::new(0, 1)).tile_id(), Some(0));
    assert!(erased.get_tile(Vector2Int::new(1, 0)).is_empty());
    assert!(erased.get_tile(Vector2Int::new(2, 1)).is_empty());

    state["mode"] = json!(3);
    tools.brush(Some(state));
    tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Drag, 2.34, 2.34, ToolPointerButton::Primary);
    tools.services.draw_extension_tool();
    assert_eq!(
        tools
            .services
            .extension_tool_shapes()
            .iter()
            .filter(|shape| matches!(shape, ToolShape::Triangle { .. }))
            .count(),
        128,
        "8x8 = 64 cells draw detailed quads"
    );
    tools.pointer(ToolPointerPhase::Drag, 320.0, 320.0, ToolPointerButton::Primary);
    tools.services.draw_extension_tool();
    let large_shapes = tools.services.extension_tool_shapes();
    assert_eq!(
        large_shapes
            .iter()
            .filter(|shape| matches!(shape, ToolShape::Triangle { .. }))
            .count(),
        0,
        "boxes over 64 cells switch to bounded outline"
    );
    assert!(large_shapes.len() <= 16, "bounded shapes, got {}", large_shapes.len());
    tools
        .services
        .extension_tool_key("Escape", true, ToolModifiers::default());
}

#[test]
fn targeting_works_across_orthogonal_isometric_staggered_and_hexagonal_projections() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);
    let origin = Vec2::new(2.5, -1.25);
    dispatch(
        &mut tools.services.session().borrow_mut(),
        "Acacia.Editor.Session.WorldNodes.SetTransform2D",
        json!({
            "node": tools.node,
            "transform": {"position": [origin.x, origin.y], "rotation": 0.0, "scale": [1.0, 1.0]}
        }),
    );

    let cases = [
        ("Orthogonal", GridKind::Square, 0_u32),
        ("Isometric", GridKind::Isometric, 0_u32),
        (
            "Staggered",
            GridKind::Staggered(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            0_u32,
        ),
        (
            "Hexagonal",
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            16_u32,
        ),
    ];

    for (projection, kind, hex_side_length) in cases {
        {
            let mut session = tools.services.session().borrow_mut();
            TileTools2D::set_field(
                &mut session,
                &tools.node,
                "Projection",
                json!({"kind": "Enum", "stringValue": projection, "typeName": "TilemapProjection"}),
            );
            TileTools2D::set_field(
                &mut session,
                &tools.node,
                "HexSideLength",
                json!({"kind": "UInt", "uintValue": hex_side_length}),
            );
        }
        tools.history("Acacia.Editor.Session.Undo.Clear");
        let layout = GridLayout::new(kind, Vec2::splat(0.32), hex_side_length as f32 / 100.0);
        let target_cell = IVec2::new(2, -1);
        let world_point = origin + layout.center(target_cell);
        tools.pointer(
            ToolPointerPhase::Down,
            world_point.x,
            world_point.y,
            ToolPointerButton::Primary,
        );
        tools.pointer(
            ToolPointerPhase::Up,
            world_point.x,
            world_point.y,
            ToolPointerButton::Primary,
        );
        assert_eq!(
            tools.data().get_tile(target_cell.to_script()).tile_id(),
            Some(0),
            "projection {projection} must target {target_cell}"
        );
        if projection == "Hexagonal" {
            tools.services.draw_extension_tool();
            let triangles = tools
                .services
                .extension_tool_shapes()
                .iter()
                .filter(|shape| matches!(shape, ToolShape::Triangle { .. }))
                .count();
            assert_eq!(triangles, 4, "hexagon preview fan draws 4 triangles");
        }
        tools.history("Acacia.Editor.Session.Undo.Undo");
        assert!(tools.data().get_tile(target_cell.to_script()).is_empty());
    }
}

#[test]
fn create_tilemap2d_makes_node_and_empty_tile_data_in_one_undo_step_and_refuses_unsaved_world() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);
    let before_nodes: BTreeSet<String> = tools
        .services
        .session()
        .borrow()
        .snapshot()
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .collect();

    tools.services.execute_extension_command(CREATE).unwrap();
    let (created_id, asset_id, file) = {
        let snapshot = tools.services.session().borrow().snapshot();
        let added: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|node| !before_nodes.contains(&node.id))
            .collect();
        assert_eq!(added.len(), 1);
        let node = added[0];
        assert_eq!(node.dimension, NodeDimension::D2);
        let tile_data = node.components["Tilemap2D"].as_table().unwrap()["TileData"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(tile_data, AssetId::NIL.to_string());
        let asset = snapshot.assets.iter().find(|asset| asset.id == tile_data).unwrap();
        assert_eq!(asset.kind, "acacia.tilemap.tiledata");
        assert!(asset.path.ends_with(".tile-data"));
        let file = tools.project.join(&asset.path);
        let decoded =
            acacia_tilemap::engine::tilemap2d::tile_data_2d_from_bytes(&std::fs::read(&file).unwrap()).unwrap();
        assert!(decoded.cell_bounds().is_empty());
        (node.id.clone(), tile_data, file)
    };
    let active = dispatch(
        &mut tools.services.session().borrow_mut(),
        "Acacia.Editor.Session.Selection.Active",
        json!({}),
    );
    assert_eq!(active.value.unwrap().as_str(), Some(created_id.as_str()));

    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert!(!file.exists());
    assert!(
        !tools
            .services
            .session()
            .borrow()
            .snapshot()
            .nodes
            .iter()
            .any(|node| node.id == created_id)
    );
    assert!(!tools.services.session().borrow().snapshot().can_undo);

    tools.history("Acacia.Editor.Session.Undo.Redo");
    assert!(file.is_file());
    assert!(
        tools
            .services
            .session()
            .borrow()
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.id == asset_id)
    );

    assert!(tools.services.session().borrow_mut().new_world(None).is_success());
    tools.history("Acacia.Editor.Session.Undo.Clear");
    let error = tools
        .services
        .execute_extension_command(CREATE)
        .unwrap_err()
        .to_string();
    assert!(error.contains("Save the world"), "expected saved-world error: {error}");
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn world_pixels_per_unit_controls_2d_paint_targeting() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);

    let empty_world = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: Default::default(),
            name: "World".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: Default::default(),
            name: "World".into(),
            order: 0,
            parent: None,
            dimension: Some("2d".into()),
            transform_3d: None,
            transform_2d: Some(TransformData2D::default()),
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    tools
        .services
        .render()
        .with_viewport(|view| {
            view.reload_world(&empty_world).unwrap();
            view.world_mut()
                .expect("viewport world loaded")
                .insert_resource(acacia_render2d::PixelsPerUnit::new(16.0));
        })
        .expect("viewport present");

    // 32 px tiles at 16 pixels per world unit are 2x2 world units each:
    // cell (2, 1) spans [4, 6] x [2, 4] with centre (5, 3).
    let target_cell = IVec2::new(2, 1);
    let center = Vec2::new(5.0, 3.0);
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, center.x, center.y, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, center.x, center.y, ToolPointerButton::Primary);
    let data = tools.data();
    assert_eq!(
        data.get_tile(target_cell.to_script()).tile_id(),
        Some(0),
        "expected cell (2, 1) painted at 16 PPU, bounds={:?}",
        data.cell_bounds()
    );
    assert!(
        data.get_tile(Vector2Int::new(15, 9)).is_empty(),
        "cell (15, 9) would only be painted at hardcoded 100 PPU"
    );

    let tiles_response = dispatch(
        &mut tools.services.session().borrow_mut(),
        acacia_tilemap_editor::routes::api::EDITOR_SESSION_TILESET_GET_TILES,
        json!({"dimension": "2d", "id": tools.tileset_id}),
    );
    let tiles_payload: Value = serde_json::from_str(tiles_response.value.unwrap().as_str().unwrap()).unwrap();
    assert!(
        tiles_payload.get("pixelsPerUnit").is_none(),
        "pixelsPerUnit belongs to the world, not the tileset payload: {tiles_payload}"
    );
}

#[test]
fn huge_box_fill_and_far_stroke_refuse_commit_and_keep_tool_active() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);

    // Paint one cell so we can verify refused commits preserve existing data.
    tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 0.10, 0.10, ToolPointerButton::Primary);
    assert_eq!(tools.data().get_tile(Vector2Int::ZERO).tile_id(), Some(0));
    tools.history("Acacia.Editor.Session.Undo.Clear");

    // 100,000 x 100,000 box fill (32 px tiles at 100 PPU = 0.32 units/cell).
    let mut state = tools.brush(None);
    state["mode"] = json!(3);
    tools.brush(Some(state.clone()));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 32_000.0, 32_000.0, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 32_000.0, 32_000.0, ToolPointerButton::Primary);
    let after_box = tools.data();
    assert_eq!(after_box.cell_bounds().size(), Vector2Int::ONE);
    assert_eq!(after_box.get_tile(Vector2Int::ZERO).tile_id(), Some(0));
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    assert_eq!(tools.services.session().borrow().active_tool().as_str(), TOOL);

    // Two far-apart cells in one paint stroke: (0, 0) and (3000, 3000) -> 9,006,001 cells.
    state["mode"] = json!(0);
    tools.brush(Some(state));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 960.10, 960.10, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 960.10, 960.10, ToolPointerButton::Primary);
    let after_stroke = tools.data();
    assert_eq!(after_stroke.cell_bounds().size(), Vector2Int::ONE);
    assert_eq!(after_stroke.get_tile(Vector2Int::ZERO).tile_id(), Some(0));
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    assert_eq!(tools.services.session().borrow().active_tool().as_str(), TOOL);
}

#[path = "tool/auto_tile.rs"]
mod auto_tile;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(WORLD_TRANSFORM_2D);
}
