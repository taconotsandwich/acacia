// A canvas mounted at an element of another canvas. Slint embeds a component
// at run time through a container element whose geometry the embedded tree
// fills; a mount is the same idea in the retained model: the element's content
// box is the mounted canvas's viewport, kept current as the host lays out,
// scrolls and resizes, on the window the host is drawn on.

use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, Vector2};
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_ui_mount::canvas::{RenderMode, UICanvas, UICanvasMount};
use acacia_ui_mount::engine::UICanvasDocumentHandle;

/// A host with one bordered, padded panel sized as a fraction of the window
/// and holding a menu it can open as a popup, a box drawn over part of the
/// panel, a box that is laid out but not shown, and a scroller whose second
/// row is a panel too.
const HOST_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { position: absolute; left: 10%; top: 10%; width: 50%; height: 50%;
  box-sizing: border-box; padding: 10px; border-width: 2px; border-style: solid; border-color: #000000; }
#scroller { position: absolute; left: 600px; top: 0; width: 100px; height: 100px; overflow: auto; }
#spacer { width: 100px; height: 80px; }
#inner { width: 100px; height: 60px; }
#menu { width: 100px; height: 50px; }
#hidden { display: none; width: 40px; height: 40px; }
#cover { position: absolute; left: 100px; top: 100px; width: 50px; height: 50px; background-color: #0000ff; }
#veiled { position: absolute; left: 0; top: 500px; width: 40px; height: 40px; visibility: hidden; }
</style></head><body><div id="panel"><div id="menu"></div></div><div id="cover"></div><div id="veiled"></div><div id="scroller"><div id="spacer"></div><div id="inner"></div></div><div id="hidden"></div></body></html>"#;

/// A mounted document that fills its viewport, with a box half its width.
const CHILD_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#fill { width: 100%; height: 100%; background-color: #ff0000; }
#half { position: absolute; left: 0; top: 0; width: 50vw; height: 10px; }
</style></head><body><div id="fill"></div><div id="half"></div></body></html>"#;

/// A window the mounted canvas names for itself, which is not the one its host
/// is drawn on.
const OTHER_WINDOW: acacia_core::WindowId = acacia_core::engine::window_id_from_raw(7);

fn loaded(markup: &str) -> Handle<NodeAsset> {
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_ui_mount::test_support::document(markup)
    ));
    handle
}

fn overlay(document: Handle<NodeAsset>, window: acacia_core::WindowId) -> UICanvas {
    UICanvas::default()
        .with_document_id_handle(document)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(window)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(800.0, 600.0))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}

fn window(width: u32, height: u32) -> WindowState {
    WindowState {
        width,
        height,
        scale_factor: 1.0,
        ..WindowState::default()
    }
}

/// A primary window of 800 by 600 holding one host canvas of [`HOST_DOC`],
/// mounted and laid out.
fn host_world() -> (World, acacia_core::Entity) {
    host_world_of(HOST_DOC)
}

/// A primary window of 800 by 600 holding one host canvas of `markup`,
/// mounted and laid out.
fn host_world_of(markup: &str) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<UICanvas>("UICanvas");
    world.register_component::<UICanvasMount>("UICanvasMount");
    world.insert_resource(acacia_window::Windows::from_primary(window(800, 600)));
    world.insert_resource(window(800, 600));
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let host = world.spawn();
    world.add_component(host, overlay(loaded(markup), PRIMARY_WINDOW_ID));
    frame(&mut world);
    (world, host)
}

/// One update's worth of the passes a mount is decided in, and the paint that
/// follows it.
fn frame(world: &mut World) {
    ui_canvas_sync_system(world);
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_paint_system(world);
}

fn element(world: &World, canvas: acacia_core::Entity, id: &str) -> acacia_core::Entity {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .and_then(|state| state.element_handle(world, id))
        .expect("the element is in the document")
}

/// Mount a canvas of [`CHILD_DOC`] at `element` of `host`, and run the frame
/// that places it.
fn mount_child(world: &mut World, host: acacia_core::Entity, element: acacia_core::Entity) -> acacia_core::Entity {
    let child = world.spawn();
    world.add_component(child, overlay(loaded(CHILD_DOC), OTHER_WINDOW));
    world.add_component(child, UICanvasMount::new(host, element));
    frame(world);
    child
}

fn rect_of(world: &World, canvas: acacia_core::Entity, selector: &str) -> Option<[f32; 4]> {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas)?;
    let node = state.query_selector(world, selector)?;
    let layout = state.layout_rect(world, node)?;
    Some([layout.x(), layout.y(), layout.width(), layout.height()])
}

fn window_rect_of(world: &World, canvas: acacia_core::Entity, selector: &str) -> Option<[f32; 4]> {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas)?;
    let node = state.query_selector(world, selector)?;
    node_window_rect(world, state, node)
}

fn layout_size(world: &World, canvas: acacia_core::Entity) -> Option<[f32; 2]> {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .and_then(|state| state.last_layout_size)
}

#[test]
fn a_mounted_canvas_is_laid_out_in_the_content_box_of_its_element() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = mount_child(&mut world, host, panel);

    // The panel is 400 by 300 at (80, 60); its border and padding leave a
    // content box of 376 by 276 at (92, 72).
    assert_eq!(layout_size(&world, child), Some([376.0, 276.0]));
    assert_eq!(rect_of(&world, child, "#fill"), Some([0.0, 0.0, 376.0, 276.0]));
    assert_eq!(
        rect_of(&world, child, "#half").map(|rect| rect[2]),
        Some(188.0),
        "viewport units are hundredths of the element's content box"
    );
    assert_eq!(
        window_rect_of(&world, child, "#fill"),
        Some([92.0, 72.0, 376.0, 276.0]),
        "the mounted canvas sits on the window where the content box is"
    );
    let store = world.resource::<UIDocumentStore>();
    assert_eq!(
        store.get(child).map(|state| state.target_window),
        Some(PRIMARY_WINDOW_ID),
        "a mounted canvas is drawn on its host's window, not the one it names"
    );
}

#[test]
fn a_mounted_canvas_follows_its_element_in_the_frame_the_host_resizes() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = mount_child(&mut world, host, panel);

    world.insert_resource(window(1000, 800));
    world.resource_mut::<acacia_window::Windows>().insert(WindowState {
        id: PRIMARY_WINDOW_ID,
        ..window(1000, 800)
    });
    frame(&mut world);

    // The panel is now 500 by 400 at (100, 80).
    assert_eq!(layout_size(&world, child), Some([476.0, 376.0]));
    assert_eq!(rect_of(&world, child, "#fill"), Some([0.0, 0.0, 476.0, 376.0]));
    assert_eq!(rect_of(&world, child, "#half").map(|rect| rect[2]), Some(238.0));
    assert_eq!(
        window_rect_of(&world, child, "#fill"),
        Some([112.0, 92.0, 476.0, 376.0])
    );
}

#[test]
fn a_mounted_canvas_moves_with_its_element_when_the_host_scrolls() {
    let (mut world, host) = host_world();
    let inner = element(&world, host, "inner");
    let child = mount_child(&mut world, host, inner);
    assert_eq!(window_rect_of(&world, child, "#fill"), Some([600.0, 80.0, 100.0, 60.0]));

    with_canvas_mut(&mut world, host, |world, state| {
        let scroller = state.query_selector(world, "#scroller").expect("scroller");
        acacia_ui_mount::systems::scroll::scroll_to(world, state, scroller, [0.0, 30.0]);
    });
    frame(&mut world);

    assert_eq!(layout_size(&world, child), Some([100.0, 60.0]));
    assert_eq!(
        window_rect_of(&world, child, "#fill"),
        Some([600.0, 50.0, 100.0, 60.0]),
        "scrolling moves the mount without laying the mounted canvas out again"
    );
}

#[test]
fn a_canvas_mounted_at_an_element_that_is_not_shown_is_laid_out_in_nothing() {
    let (mut world, host) = host_world();
    let hidden = element(&world, host, "hidden");
    let child = mount_child(&mut world, host, hidden);
    assert_eq!(layout_size(&world, child), None);
    assert_eq!(window_rect_of(&world, child, "#fill"), None);

    let stale = mount_child(&mut world, host, acacia_core::Entity::PLACEHOLDER);
    assert_eq!(layout_size(&world, stale), None);
}

#[test]
fn a_mounted_canvas_draws_no_entry_of_its_own() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    let child = mount_child(&mut world, host, panel);
    let entries: Vec<_> = world
        .resource::<UIOverlayDrawList>()
        .entries
        .iter()
        .map(|entry| entry.entity)
        .collect();
    assert_eq!(
        entries,
        vec![host],
        "a mounted canvas is drawn by its host, never over the whole window"
    );
    assert!(world.resource::<UIDocumentStore>().contains(child));
}

mod focus;
mod input;
mod modal;
mod paint;
mod popup;
mod setting;
mod stacking;
mod wheel;
mod window_hit;
