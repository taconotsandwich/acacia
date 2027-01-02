// A canvas mounted at an element of another canvas is drawn inside the boxes
// holding that element, so a wheel none of its own boxes takes goes on to
// those boxes on its host.

use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2};
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount};
use acacia_ui_mount::engine::UICanvasDocumentHandle;

/// A host whose scroller holds `#inner`, the element the canvas is mounted
/// at, above 200 more pixels of content.
const HOST_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scroller { position: absolute; left: 0; top: 0; width: 100px; height: 100px; overflow-y: scroll; }
#inner { width: 80px; height: 60px; }
#rest { width: 80px; height: 200px; }
</style></head><body><div id="scroller"><div id="inner"></div><div id="rest"></div></div></body></html>"#;

/// A mounted document with one box filling it and nothing that scrolls.
const FLAT_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#fill { width: 100%; height: 100%; }
</style></head><body><div id="fill"></div></body></html>"#;

/// On `#inner`, clear of the scroller's bar.
const ON_INNER: [f32; 2] = [40.0, 30.0];

fn loaded(markup: &str) -> Handle<NodeAsset> {
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_ui_mount::test_support::document(markup)
    ));
    handle
}

fn overlay(document: Handle<NodeAsset>) -> UICanvas {
    UICanvas::default()
        .with_document_id_handle(document)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(PRIMARY_WINDOW_ID)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(200.0, 100.0))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}

fn window() -> WindowState {
    WindowState {
        width: 200,
        height: 100,
        scale_factor: 1.0,
        ..WindowState::default()
    }
}

/// Every pass a mount is decided in, up to the text its documents shape.
fn settle(world: &mut World) {
    ui_canvas_sync_system(world);
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}

/// A window holding a canvas of [`HOST_DOC`] and a canvas of [`FLAT_DOC`]
/// mounted at its `#inner`, with everything routing reads.
fn mounted_world() -> (World, acacia_core::Entity, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<UICanvas>("UICanvas");
    world.register_component::<UICanvasMount>("UICanvasMount");
    world.insert_resource(acacia_window::Windows::from_primary(window()));
    world.insert_resource(window());
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(acacia_ui_paint::UIDrawList::new());
    world.insert_resource(acacia_ui_paint::UIOverlayDrawList::new());
    world.insert_resource(acacia_ui_paint::UIScreenCameraDrawList::new());
    world.insert_resource(acacia_ui_paint::UIWorldSpaceDrawList::new());
    let host = world.spawn();
    world.add_component(host, overlay(loaded(HOST_DOC)));
    settle(&mut world);

    let inner = canvas(&world, host)
        .element_handle(&world, "inner")
        .expect("the host addresses #inner");
    let child = world.spawn();
    world.add_component(child, overlay(loaded(FLAT_DOC)));
    world.add_component(child, UICanvasMount::new(host, inner));
    settle(&mut world);
    (world, host, child)
}

#[test]
fn a_wheel_over_a_mounted_canvas_with_no_box_to_scroll_scrolls_the_box_holding_it() {
    let (mut world, host, child) = mounted_world();
    let scroller = node_index(&world, host, "#scroller");

    hover_at(&mut world, ON_INNER);
    assert_eq!(
        canvas(&world, child).hovered_node,
        Some(node_index(&world, child, "#fill")),
        "the pointer on the mount is on the mounted canvas"
    );

    wheel_at(&mut world, ON_INNER, [0.0, -20.0]);
    assert_eq!(offset_of(&world, host, "#scroller"), [0.0, 20.0]);
    assert_eq!(
        frame_scrolls(&world),
        vec![(scroller, [0.0, 20.0])],
        "the host publishes what its own box took"
    );
}
