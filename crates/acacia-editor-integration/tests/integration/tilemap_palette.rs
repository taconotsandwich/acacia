//! The tilemap editor's palette overlay in the editor shell.

use acacia_rendering_editor::viewport::ViewportRenderer;
extern crate acacia_tilemap3d_editor;
extern crate acacia_tilemap_editor;

use crate::editor_driver::{fixture_from, host_frame, managed_session_turn, run_until_idle};
use acacia_app::App;
use acacia_editor::{
    host::EditorHost,
    session::EditorSession,
    state::{NodeDimension, ToolId},
};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::{
        fixture::{build_fixture_assembly, managed_editor_dir},
        presentation::EditorDeclarationSnapshot,
    },
    session_thread::SessionThread,
};
use acacia_editor_protocol::{EditorHostRequest, routes::api};
use acacia_editor_ui::authoring::EditorAuthoring;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};
use {
    acacia_ui_api::UIElementRect,
    acacia_ui_mount::{UIDocumentStore, UISelectionKey},
};

const PALETTE: &str = "acacia.tilemap.palette";
const BODY: &str = "tilemap-palette";
const TOOL: &str = "acacia.tilemap3d.paint";
const INITIALIZE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap3D;
using Acacia.Engine.Tilemap3D;
public static class PaletteFixture {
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

fn write(session: &mut EditorSession, path: &str, bytes: &[u8]) -> String {
    let response = EditorHost.dispatch(
        session,
        EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_WRITE_BYTES)
            .with_argument("path", path.into())
            .with_argument("bytes", BASE64.encode(bytes).into())
            .with_argument("undoLabel", "Palette fixture".into()),
    );
    assert!(response.is_success(), "{response:?}");
    response.value.unwrap().as_str().unwrap().to_string()
}

fn palette_editor() -> ([tempfile::TempDir; 2], App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let build = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(
        &managed_editor_dir(),
        build.path(),
        &[("PaletteFixture.cs", INITIALIZE)],
    );
    let (mut session, _) =
        EditorSession::create_project(project.path().join("project"), Some("sample-core".into())).unwrap();
    let response = EditorHost.dispatch(
        &mut session,
        EditorHostRequest::new(api::PROJECT_ENGINE_PACKAGES_SET_ENABLED).with_argument(
            "enabled",
            acacia_editor_protocol::EditorHostValue::List(vec!["acacia-tilemap3d".into(), "acacia-ui".into()]),
        ),
    );
    assert!(response.is_success(), "{response:?}");
    session.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    assert!(session.new_world(Some("assets/palette.acacia".into())).is_success());
    let (result, node) = session.create_node_with_preset("Tiles", &["Tilemap3D"], NodeDimension::D3);
    assert!(result.is_success(), "{result:?}");
    let node = node.unwrap();
    let mesh = write(
        &mut session,
        "assets/palette.mesh",
        &acacia_mesh::encode_mesh(&acacia_mesh::primitives::cube_mesh()).unwrap(),
    );
    let material = write(
        &mut session,
        "assets/palette-material.acaciadata",
        b"type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0,1.0,1.0,1.0]\nalpha_mode = \"opaque\"\n",
    );
    let mut tileset = String::from(
        "type = \"acacia.tilemap.tileset3d\"\n\
         [[auto_tile_sets]]\n\
         name = \"Structure\"\n\
         mode = \"sides\"\n\
         [[auto_tile_sets.terrains]]\n\
         name = \"Wall\"\n\
         color = [0.4, 0.5, 0.8, 1.0]\n\
         [[auto_tile_sets.terrains]]\n\
         name = \"Floor\"\n\
         color = [0.3, 0.7, 0.4, 1.0]\n",
    );
    for id in 7..=30 {
        let name = if id == 30 {
            "Ramp".to_string()
        } else {
            format!("Tile {id}")
        };
        tileset.push_str(&format!(
            "[[tiles]]\nid = {id}\nname = \"{name}\"\n[[tiles.parts]]\nmesh = \"{mesh}\"\nmaterial = \"{material}\"\n"
        ));
    }
    let tileset = write(&mut session, "assets/palette-tiles.acaciadata", tileset.as_bytes());
    let request: EditorHostRequest = serde_json::from_value(json!({
        "api": api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        "arguments": {"node": node, "componentType": {"stableId": "acacia.tilemap.Tilemap3D", "displayName": "Tilemap 3D"}, "path": "Tileset", "value": {"kind": "Value", "value": {"asset": tileset}}}
    })).unwrap();
    assert!(EditorHost.dispatch(&mut session, request).is_success());
    assert!(session.save_world().is_success());
    assert!(session.select_node(&node).is_success());
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: Box::new(ViewportRenderer::new_without_gpu(256, 256)),
                asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            }),
            logs,
        })
        .map(|services| services.with_linked_editors(Rc::new(acacia_editor_rs::LinkedEditorSession::default())))
        .map_err(Into::into)
    })
    .unwrap();
    thread
        .handle()
        .with_services(move |services| {
            services
                .reload_extensions(Some(&assembly))
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    assert!(
        thread
            .handle()
            .command(|session| session.activate_tool(TOOL))
            .unwrap()
            .is_success()
    );
    thread
        .handle()
        .with_services(|services| {
            services.sync_active_tool();
            services.sync_viewport_overlays();
        })
        .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    // chrome::install enforces this primary-window minimum.
    {
        let mut windows = app.world.resource_mut::<Windows>();
        let window = windows.primary_mut().unwrap();
        window.width = 1100;
        window.height = 720;
    }
    {
        let mut window = app.world.resource_mut::<WindowState>();
        window.width = 1100;
        window.height = 720;
    }
    window_focus(&mut app, true);
    pointer_frame(&mut app, [0.0, 0.0], false);
    carry_declarations(&mut app, &thread);
    assert!(
        thread
            .handle()
            .dispatch(EditorHostRequest::new(api::EDITOR_SESSION_UNDO_CLEAR))
            .is_success()
    );
    ([project, build], app, thread, entity)
}

fn brush(thread: &SessionThread) -> Value {
    let response = thread.handle().dispatch(
        EditorHostRequest::new(acacia_tilemap_editor::routes::api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE)
            .with_argument("dimension", "3d".into()),
    );
    assert!(response.is_success(), "{response:?}");
    serde_json::to_value(response.value.unwrap()).unwrap()
}

fn row(app: &App, tile: i64) -> Option<UIElementRect> {
    let store = app.world.resource::<UIDocumentStore>();
    let (_, document) = store
        .iter()
        .find(|(_, document)| document.element_handle(&app.world, BODY).is_some())
        .unwrap();
    let view = document.element_handle(&app.world, "tiles").unwrap();
    let button = document.collection_item_handle(&app.world, view, &UISelectionKey::Integer(tile), "tile")?;
    Some(acacia_ui_mount::presentation_element_rect(&app.world, document, button).unwrap())
}

fn center(rect: UIElementRect) -> [f32; 2] {
    [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
}
fn inside(inner: UIElementRect, outer: UIElementRect) -> bool {
    inner.width.get() > 0.0
        && inner.height.get() > 0.0
        && inner.x >= outer.x - 0.1
        && inner.y >= outer.y - 0.1
        && inner.x + inner.width.get() <= outer.x + outer.width.get() + 0.1
        && inner.y + inner.height.get() <= outer.y + outer.height.get() + 0.1
}
fn click(app: &mut App, control: &str) {
    let rect = content_rect(app, BODY, control).1;
    click_at(app, center(rect));
}

fn assert_no_history(thread: &SessionThread, stage: &str) {
    let view = thread.handle().read();
    assert!(
        !view.snapshot.can_undo,
        "{stage}: unexpected undo {}",
        view.snapshot.undo_label
    );
}

#[test]
fn mounted_palette_fits_and_edits_the_brush_at_the_minimum_window_size() {
    let _turn = managed_session_turn();
    let (_dirs, mut app, thread, entity) = palette_editor();
    let (shown, panel) = panel_for(&app, entity, PALETTE);
    assert!(shown);
    assert_eq!(
        (7..=30).filter(|tile| row(&app, *tile).is_some()).count(),
        24,
        "Mounted must hydrate the actual collection"
    );
    for control in [
        "tile-search",
        "mode-paint",
        "mode-erase",
        "mode-pick",
        "mode-boxfill",
        "mode-boxerase",
        "mode-autotile",
        "floor-PositiveX",
        "floor-PositiveY",
        "floor-PositiveZ",
        "floor-level",
        "tiles",
    ] {
        let rect = content_rect(&app, BODY, control).1;
        assert!(inside(rect, panel), "{control} {rect:?} escapes actual panel {panel:?}");
    }
    let world = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "world-input").unwrap(),
        )
        .unwrap()
    };
    assert!(
        inside(panel, world),
        "panel {panel:?} escapes minimum-window viewport {world:?}"
    );
    assert_no_history(&thread, "after mount, before input");
    click(&mut app, "mode-erase");
    assert_eq!(brush(&thread)["mode"], 1);
    click(&mut app, "mode-pick");
    assert_eq!(brush(&thread)["mode"], 2);
    click(&mut app, "mode-boxfill");
    assert_eq!(brush(&thread)["mode"], 3);
    click(&mut app, "mode-boxerase");
    assert_eq!(brush(&thread)["mode"], 4);
    click(&mut app, "mode-autotile");
    assert_eq!(brush(&thread)["mode"], 5);
    assert_eq!(brush(&thread)["autoTileSet"], 0);
    assert_eq!(brush(&thread)["autoTileTerrain"], 0);
    let auto_controls = content_rect(&app, BODY, "auto-tile-controls").1;
    assert!(
        inside(auto_controls, panel),
        "auto-tile-controls {auto_controls:?} escapes actual panel {panel:?}"
    );
    let terrain_one = {
        let store = app.world.resource::<UIDocumentStore>();
        let (_, document) = store
            .iter()
            .find(|(_, document)| document.element_handle(&app.world, BODY).is_some())
            .unwrap();
        let view = document.element_handle(&app.world, "auto-tile-terrains").unwrap();
        let button = document
            .collection_item_handle(&app.world, view, &UISelectionKey::Integer(1), "auto-tile-terrain")
            .expect("second auto-tile terrain must be rendered");
        acacia_ui_mount::presentation_element_rect(&app.world, document, button).unwrap()
    };
    assert!(
        inside(terrain_one, panel),
        "auto-tile terrain button {terrain_one:?} escapes actual panel {panel:?}"
    );
    click_at(&mut app, center(terrain_one));
    assert_eq!(brush(&thread)["autoTileTerrain"], 1);
    click(&mut app, "mode-paint");
    assert_eq!(brush(&thread)["mode"], 0);
    assert_no_history(&thread, "after mode controls");
    click(&mut app, "floor-PositiveX");
    assert_eq!(brush(&thread)["transform"]["floorAxis"], 2);
    click(&mut app, "floor-PositiveZ");
    assert_eq!(brush(&thread)["transform"]["floorAxis"], 4);
    click(&mut app, "floor-PositiveY");
    assert_eq!(brush(&thread)["transform"]["floorAxis"], 0);
    assert_no_history(&thread, "after axis controls");
    click(&mut app, "floor-level");
    field_focus::retype(&mut app, "3");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(brush(&thread)["transform"]["floorLevel"], 3);
    assert_no_history(&thread, "after floor level");
    let grid = content_rect(&app, BODY, "tiles").1;
    assert!(
        !inside(row(&app, 30).unwrap(), grid),
        "fixture must require real scrolling"
    );
    {
        let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, center(grid), &[]);
        frames.drive_wheel(
            PRIMARY_WINDOW_ID,
            acacia_window::WindowWheel {
                unit: acacia_window::WindowWheelUnit::Lines,
                phase: acacia_window::WindowWheelPhase::Moved,
                delta: [0.0, -1000.0],
            },
        );
    }
    host_frame(&mut app);
    run_until_idle(&mut app);
    let last = row(&app, 30).unwrap();
    assert!(
        inside(last, grid),
        "real wheel must reveal last tile: {last:?} in {grid:?}"
    );
    click_at(&mut app, center(last));
    assert_eq!(brush(&thread)["tileId"], 30);
    assert_eq!(active_tool(&thread).as_str(), TOOL);
    assert_no_history(&thread, "after scroll and tile selection");
    click(&mut app, "tile-search");
    field_focus::retype(&mut app, "rAm");
    assert_eq!((7..=30).filter(|tile| row(&app, *tile).is_some()).count(), 1);
    let found = row(&app, 30).unwrap();
    assert!(
        inside(found, grid),
        "filtered row {found:?} must be visible in {grid:?}"
    );
    click_at(&mut app, center(found));
    assert_eq!(brush(&thread)["tileId"], 30);
    assert_eq!(brush(&thread)["transform"]["orientation"], 0);
    assert_no_history(&thread, "after filtering and selection");
    let old_canvas = content_rect(&app, BODY, "tile-search").0;
    thread
        .handle()
        .with_services(|services| {
            assert!(services.activate_tool("select").is_success());
            services.sync_active_tool();
            services.sync_viewport_overlays();
        })
        .unwrap();
    carry_declarations(&mut app, &thread);
    assert!(!panel_for(&app, entity, PALETTE).0);
    thread
        .handle()
        .with_services(|services| {
            services
                .reload_extensions(None)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    carry_declarations(&mut app, &thread);
    assert!(
        app.world.resource::<UIDocumentStore>().get(old_canvas).is_none(),
        "retiring the overlay must unmount its old document"
    );
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .all(|entry| !entry.message.contains("failed") && !entry.message.contains("InvalidEntity")),
        "normal deactivation and retirement must not report lifecycle failures"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, if pressed { &["LeftButton"] } else { &[] });
    host_frame(app);
}

fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Give the window focus or take it away, as the platform reports either.
fn window_focus(app: &mut App, focused: bool) {
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(focused),
        });
}

/// Hand the shell the session's declarations, as the app does with each
/// session frame; this driver has no app.
fn carry_declarations(app: &mut App, thread: &SessionThread) {
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(app);
}

fn panel_for(app: &App, entity: acacia_core::Entity, overlay: &str) -> (bool, UIElementRect) {
    let store = app.world.resource::<UIDocumentStore>();
    let shell = store.get(entity).unwrap();
    let view = shell.element_handle(&app.world, "viewport-overlays").unwrap();
    let key = UISelectionKey::Text(overlay.into());
    let item = shell
        .collection_item_handle(&app.world, view, &key, "viewport-overlay")
        .expect("the overlay has a panel in the viewport");
    let content = shell
        .collection_item_handle(&app.world, view, &key, "viewport-overlay-content")
        .unwrap();
    (
        !acacia_ui_mount::presentation_hidden(&app.world, shell, item).unwrap(),
        acacia_ui_mount::presentation_element_rect(&app.world, shell, content).unwrap(),
    )
}

fn content_rect(app: &App, root: &str, element: &str) -> (acacia_core::Entity, UIElementRect) {
    let store = app.world.resource::<UIDocumentStore>();
    let (canvas, document) = store
        .iter()
        .find(|(_, document)| document.element_handle(&app.world, root).is_some())
        .unwrap_or_else(|| panic!("no canvas presents {root}"));
    let handle = document.element_handle(&app.world, element).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, handle).unwrap();
    (*canvas, rect)
}

fn active_tool(thread: &SessionThread) -> ToolId {
    thread.handle().read().snapshot.active_tool.clone()
}

mod field_focus {
    use super::*;

    fn type_text(app: &mut App, text: &str) {
        let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(text.into())),
        });
        app.update();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(app);
    }

    /// Select everything the focused field holds and type `text` over it.
    pub(super) fn retype(app: &mut App, text: &str) {
        viewport::keys(app, &[("End", true), ("End", false)]);
        viewport::keys(
            app,
            &[
                ("ShiftLeft", true),
                ("Home", true),
                ("Home", false),
                ("ShiftLeft", false),
            ],
        );
        type_text(app, text);
    }
}

mod viewport {
    use super::*;
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

    pub(super) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        keys_in(app, PRIMARY_WINDOW_ID, edges);
    }

    /// Send key edges to `window`, routing its menu shortcuts as the host does
    /// before the update that reads them.
    fn keys_in(app: &mut App, window: acacia_window::WindowId, edges: &[(&str, bool)]) {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (key, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: window,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: *pressed,
                },
            });
        }
        run_until_idle(app);
    }
}
