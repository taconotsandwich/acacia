use acacia_app::{App, FrameExecution, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2, WindowId};
use acacia_input::InputPlugin;
use acacia_inspection::InspectionRegistry;
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentStore};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowState, Windows};
use uuid::Uuid;

use super::*;
use crate::plugin::UIPlugin;

fn loaded_document(markup: &str) -> Handle<NodeAsset> {
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_ui_mount::test_support::document(markup)
    ));
    handle
}

fn overlay_canvas(document: Handle<NodeAsset>, sort_order: i16, target_window: WindowId) -> UICanvas {
    UICanvas::default()
        .with_document_id_handle(document)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(target_window)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(sort_order))
        .with_reference_resolution(Vector2::new(800.0, 600.0))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}

fn inspection_test_app() -> App {
    let mut app = App::new();
    let primary = WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    };
    let mut windows = Windows::from_primary(primary.clone());
    windows.states.insert(
        acacia_core::engine::window_id_from_raw(2),
        WindowState {
            width: 400,
            height: 300,
            scale_factor: 1.0,
            ..WindowState::default()
        },
    );
    app.add_resource(primary);
    app.add_resource(windows);
    app.add_plugin(InputPlugin);
    app.add_plugin(UIPlugin);
    app
}

fn spawn_canvas_with_id(app: &mut App, markup: &str, sort_order: i16, window: WindowId, key: &str) -> (Entity, Uuid) {
    let entity = app.world.spawn();
    let uuid = app.world.assign_id(entity);
    let handle = loaded_document(markup);
    app.world
        .add_component(entity, overlay_canvas(handle, sort_order, window));
    app.run_frame(FrameExecution::UpdateOnly);
    if let Some(instance) = app.world.resource_mut::<UIDocumentStore>().get_mut(entity) {
        instance.document_key = Some(key.to_string());
    }
    (entity, uuid)
}

#[test]
fn ui_plugin_registers_the_ui_domain() {
    let mut app = App::new();
    app.add_plugin(UIPlugin);
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&UI_INSPECTION_DOMAIN));
}

#[test]
fn capture_names_the_document_asset_each_canvas_mounts() {
    let mut app = inspection_test_app();
    ui_inspection_provider().prepare(&mut app);
    let document = loaded_document("<!DOCTYPE html><html><body><div>Hi</div></body></html>");
    let document_id = document.id();
    let entity = app.world.spawn();
    let uuid = app.world.assign_id(entity);
    app.world
        .add_component(entity, overlay_canvas(document, 0, PRIMARY_WINDOW_ID));
    app.run_frame(FrameExecution::UpdateOnly);

    let records = ui_inspection_provider().capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 1);
    let canvas = decode_ui_canvas(&records[0].payload).unwrap();
    assert_eq!(canvas.canvas_entity, uuid);
    assert_eq!(canvas.document_asset, Some(document_id.value()));
}

#[test]
fn capture_without_prepare_returns_empty() {
    let mut app = inspection_test_app();
    let _ = spawn_canvas_with_id(
        &mut app,
        "<!DOCTYPE html><html><body><div>Hi</div></body></html>",
        0,
        PRIMARY_WINDOW_ID,
        "assets/ui/a.html",
    );
    let records = ui_inspection_provider().capture(&app.world, &[]).unwrap();
    assert!(records.is_empty());
}

#[test]
fn capture_snapshots_canvases_hierarchy_geometry_flags_and_styles() {
    let mut app = inspection_test_app();
    ui_inspection_provider().prepare(&mut app);

    let main_markup = r#"
        <html><head><style>
            html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
            #hud { width: 320px; height: 120px; overflow: hidden; background-color: #102030; }
            #play-btn { width: 140px; height: 40px; padding-left: 8px; border-width: 0; color: #ff0000; }
            #hidden-lbl { display: none; }
            #off-btn { width: 80px; height: 24px; }
        </style></head><body>
            <div id="hud" acacia-id="hud-root" class="panel primary">
                <button id="play-btn" acacia-id="play-action" command="--start-game">Play</button>
                <label id="hidden-lbl" acacia-id="secret-label">Secret</label>
                <button id="off-btn" acacia-id="off-button" disabled>Disabled</button>
            </div>
        </body></html>"#;
    let (_, canvas1_uuid) = spawn_canvas_with_id(&mut app, main_markup, 1, PRIMARY_WINDOW_ID, "assets/ui/hud.html");
    let (_, canvas2_uuid) = spawn_canvas_with_id(
        &mut app,
        "<!DOCTYPE html><html><body><div id=\"minimap\">Map</div></body></html>",
        2,
        acacia_core::engine::window_id_from_raw(2),
        "assets/ui/minimap.html",
    );

    // Move and press the pointer over `#play-btn` (`y` near 12px inside `#hud`).
    {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [20.0, 12.0], &["LeftButton"]);
    }
    app.run_frame(FrameExecution::UpdateOnly);

    let records = ui_inspection_provider().capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].identity.entity, canvas1_uuid);
    assert_eq!(records[1].identity.entity, canvas2_uuid);

    let hud_canvas = decode_ui_canvas(&records[0].payload).unwrap();
    assert_eq!(hud_canvas.canvas_entity, canvas1_uuid);
    assert_eq!(hud_canvas.sort_order, SortOrder::new(1));
    assert_eq!(hud_canvas.render_mode, UICanvasRenderMode::ScreenSpaceOverlay);
    assert_eq!(hud_canvas.scale_mode, UICanvasScaleMode::ConstantPixelSize);
    assert_eq!(hud_canvas.target_window, PRIMARY_WINDOW_ID.value());
    assert_eq!(hud_canvas.document_path.as_deref(), Some("assets/ui/hud.html"));
    assert_eq!(hud_canvas.reference_resolution, [800.0, 600.0]);
    assert_eq!(hud_canvas.viewport_size, Some([800.0, 600.0]));

    let hud_el = hud_canvas
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("hud"))
        .unwrap();
    assert_eq!(hud_el.authored_id.as_deref(), Some("hud-root"));
    assert_eq!(hud_el.tag, "div");
    assert_eq!(hud_el.classes, vec!["panel".to_string(), "primary".to_string()]);
    assert_eq!(hud_el.layout_rect, Some([0.0, 0.0, 320.0, 120.0]));
    assert_eq!(hud_el.clip_rect, Some([0.0, 0.0, 320.0, 120.0]));
    assert!(hud_el.visible);
    assert_eq!(hud_el.children.len(), 3);
    assert!(
        hud_el
            .computed_styles
            .iter()
            .any(|s| s.property == "background-color" && s.value == "#102030")
    );

    let play_btn = hud_canvas
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("play-btn"))
        .unwrap();
    assert_eq!(play_btn.parent_node, Some(hud_el.node_index));
    assert_eq!(play_btn.authored_id.as_deref(), Some("play-action"));
    assert_eq!(play_btn.text_preview.as_deref(), Some("Play"));
    assert!(play_btn.visible);
    assert!(play_btn.interactive);
    assert!(play_btn.hovered);
    assert!(play_btn.pressed);
    assert!(!play_btn.disabled);
    let border = play_btn.layout_rect.unwrap();
    let content = play_btn.content_rect.unwrap();
    assert!((content[0] - (border[0] + 8.0)).abs() < 0.01);
    assert_eq!(play_btn.clip_rect, Some([0.0, 0.0, 320.0, 120.0]));
    assert!(
        play_btn
            .computed_styles
            .iter()
            .any(|s| s.property == "color" && s.value == "#ff0000")
    );

    let hidden_lbl = hud_canvas
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("hidden-lbl"))
        .unwrap();
    assert!(!hidden_lbl.visible);
    assert!(hidden_lbl.display_none);
    assert!(hidden_lbl.layout_rect.is_none());

    let off_btn = hud_canvas
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("off-btn"))
        .unwrap();
    assert!(off_btn.disabled);

    let filtered_query = encode_ui_query(&UIInspectionQuery {
        canvas_entity: Some(canvas1_uuid),
        selected_node: None,
        selected_element_id: Some("play-action".to_string()),
        style_mode: UIStyleInspectionMode::SummaryOnly,
        style_property_filter: Some("padding".to_string()),
        include_hidden: false,
    })
    .unwrap();
    let filtered_records = ui_inspection_provider().capture(&app.world, &filtered_query).unwrap();
    assert_eq!(filtered_records.len(), 1);
    let filtered = decode_ui_canvas(&filtered_records[0].payload).unwrap();
    assert!(
        filtered
            .elements
            .iter()
            .all(|el| el.id_attr.as_deref() != Some("hidden-lbl")),
        "include_hidden=false filters display:none nodes"
    );
    assert!(
        filtered.elements.iter().all(|el| el.computed_styles.is_empty()),
        "SummaryOnly keeps per-node style lists empty"
    );
    let detail = filtered.selected_computed_styles.expect("selected element styles");
    assert_eq!(detail.node_index, play_btn.node_index);
    assert!(detail.entries.iter().all(|e| e.property.contains("padding")));
    let padding_left = detail.entries.iter().find(|e| e.property == "padding-left").unwrap();
    assert_eq!(padding_left.value, "8px");
    assert!(padding_left.non_initial);
}

#[test]
fn pressed_node_records_only_the_captured_canvas_on_a_window() {
    let mut app = inspection_test_app();
    ui_inspection_provider().prepare(&mut app);

    let markup = r#"
        <html><head><style>
            html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
            #btn { width: 140px; height: 40px; }
        </style></head><body>
            <button id="btn">Press</button>
        </body></html>"#;
    let (_, back_uuid) = spawn_canvas_with_id(&mut app, markup, 0, PRIMARY_WINDOW_ID, "assets/ui/back.html");
    let (_, front_uuid) = spawn_canvas_with_id(&mut app, markup, 1, PRIMARY_WINDOW_ID, "assets/ui/front.html");

    {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [20.0, 12.0], &["LeftButton"]);
    }
    app.run_frame(FrameExecution::UpdateOnly);

    let records = ui_inspection_provider().capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 2);
    let canvases: Vec<_> = records
        .iter()
        .map(|record| decode_ui_canvas(&record.payload).unwrap())
        .collect();
    let front = canvases
        .iter()
        .find(|canvas| canvas.canvas_entity == front_uuid)
        .expect("front canvas inspected");
    let back = canvases
        .iter()
        .find(|canvas| canvas.canvas_entity == back_uuid)
        .expect("back canvas inspected");
    let front_btn = front
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("btn"))
        .expect("front button inspected");
    assert_eq!(front.pressed_node, Some(front_btn.node_index));
    assert_eq!(back.pressed_node, None);
}
