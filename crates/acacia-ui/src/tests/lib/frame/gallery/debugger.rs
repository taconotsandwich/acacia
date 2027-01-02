use crate::inspection::{
    UI_INSPECTION_DOMAIN, UIInspectionProvider, UIInspectionQuery, UIStyleInspectionMode, decode_ui_canvas,
    encode_ui_query,
};
use crate::plugin::UIPlugin;
use acacia_app::{App, FrameExecution, SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2};
use acacia_input::InputPlugin;
use acacia_inspection::InspectionProvider;
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentStore};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowState};

fn gallery_document(markup: &str) -> Handle<NodeAsset> {
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_ui_mount::test_support::document(markup)
    ));
    handle
}

#[test]
fn live_debugger_gallery_exposes_layout_flags_geometry_and_computed_styles() {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 960,
        height: 540,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_plugin(InputPlugin);
    app.add_plugin(UIPlugin);
    UIInspectionProvider.prepare(&mut app);

    let markup = r#"
        <html><head><style>
            html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
            #gallery-card {
                display: flex;
                flex-direction: column;
                width: 400px;
                height: 240px;
                padding: 12px;
                gap: 8px;
                overflow: hidden;
                background-color: #1c2430;
                border-width: 2px;
                border-style: solid;
                border-color: #46607a;
                border-radius: 6px;
            }
            #gallery-title { font-size: 18px; color: #f0f4f8; }
            #gallery-primary {
                width: 140px;
                height: 36px;
                padding-left: 10px;
                background-color: #2f6fed;
                color: #ffffff;
            }
            #gallery-disabled { width: 120px; height: 32px; opacity: 0.5; }
            #gallery-hidden { display: none; }
        </style></head><body>
            <div id="gallery-card" acacia-id="gallery-card" class="card">
                <label id="gallery-title" acacia-id="gallery-title">UI Debugger Gallery</label>
                <button id="gallery-primary" acacia-id="gallery-primary"
                        command="--inspect-action">Inspect Me</button>
                <button id="gallery-disabled" acacia-id="gallery-disabled" disabled>Muted</button>
                <span id="gallery-hidden" acacia-id="gallery-hidden">Hidden Node</span>
            </div>
        </body></html>"#;

    let canvas = app.world.spawn();
    let canvas_uuid = app.world.assign_id(canvas);
    app.world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(gallery_document(markup))
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(960.0, 540.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    app.run_frame(FrameExecution::UpdateOnly);
    if let Some(instance) = app.world.resource_mut::<UIDocumentStore>().get_mut(canvas) {
        instance.document_key = Some("gallery/debugger.html".to_string());
    }

    // Hover and press the primary gallery button.
    {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [40.0, 52.0], &["LeftButton"]);
    }
    app.run_frame(FrameExecution::UpdateOnly);

    assert_eq!(UIInspectionProvider.domain(), UI_INSPECTION_DOMAIN);
    let query = encode_ui_query(&UIInspectionQuery {
        canvas_entity: Some(canvas_uuid),
        selected_node: None,
        selected_element_id: Some("gallery-primary".into()),
        style_mode: UIStyleInspectionMode::NonInitial,
        style_property_filter: None,
        include_hidden: true,
    })
    .unwrap();
    let records = UIInspectionProvider.capture(&app.world, &query).unwrap();
    assert_eq!(records.len(), 1);
    let inspected = decode_ui_canvas(&records[0].payload).unwrap();
    assert_eq!(inspected.document_path.as_deref(), Some("gallery/debugger.html"));
    assert_eq!(inspected.viewport_size, Some([960.0, 540.0]));

    let card = inspected
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("gallery-card"))
        .unwrap();
    assert_eq!(card.layout_rect, Some([0.0, 0.0, 428.0, 268.0]));
    assert_eq!(card.content_rect, Some([14.0, 14.0, 400.0, 240.0]));
    assert_eq!(card.clip_rect, Some([0.0, 0.0, 428.0, 268.0]));
    assert!(
        card.computed_styles
            .iter()
            .any(|s| s.property == "flex-direction" && s.value == "column")
    );

    let disabled = inspected
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("gallery-disabled"))
        .unwrap();
    assert!(disabled.disabled);
    assert!(
        disabled
            .computed_styles
            .iter()
            .any(|s| s.property == "opacity" && s.value == "0.5")
    );

    let hidden = inspected
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("gallery-hidden"))
        .unwrap();
    assert!(!hidden.visible);
    assert!(hidden.display_none);

    let primary_detail = inspected.selected_computed_styles.expect("gallery primary styles");
    let primary = inspected
        .elements
        .iter()
        .find(|el| el.node_index == primary_detail.node_index)
        .unwrap();
    assert!(primary.interactive);
    assert!(primary.hovered);
    assert!(primary.pressed);
    assert!(
        primary_detail
            .entries
            .iter()
            .any(|s| s.property == "background-color" && s.value == "#2f6fed" && s.non_initial)
    );
}
