//! A canvas mounted at an element of another canvas is drawn by that host, in
//! the host's batches at the element, and by no other canvas drawing the
//! same document. Drawing it there leaves it in the store as it was, with the
//! listeners registered on it.

use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::sync::{Arc, Mutex};

use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_events::EngineEventQueue;
use acacia_loader::Handle;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIDispatchOutcome, UIEventId, UIEventPhase,
    UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerId, UIListenerOptions, UIPointerButton,
    UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType,
};
use acacia_ui_mount::UIActionSink;
use acacia_ui_mount::action_events::dispatch::dispatch_next;
use acacia_ui_mount::canvas::{RenderMode, UICanvas, UICanvasMount};

/// A host with one bordered, padded panel.
pub(super) const HOST_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { position: absolute; left: 80px; top: 60px; width: 400px; height: 300px;
  box-sizing: border-box; padding: 10px; border-width: 2px; border-style: solid; border-color: #000000; }
</style></head><body><div id="panel"></div></body></html>"#;

/// A mounted document that fills its viewport in red.
pub(super) const CHILD_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#fill { width: 100%; height: 100%; background-color: #ff0000; }
</style></head><body><div id="fill"></div></body></html>"#;

pub(super) const FILL: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

pub(super) fn overlay(markup: &str) -> UICanvas {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_ui_mount::test_support::document(markup)
    ));
    UICanvas::default()
        .with_document_id_handle(handle)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(PRIMARY_WINDOW_ID)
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

fn window() -> WindowState {
    WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    }
}

/// A world with a primary window, a document store and the draw lists paint
/// fills.
pub(super) fn paint_world() -> World {
    let mut world = World::new();
    world.register_component::<UICanvas>("UICanvas");
    world.register_component::<UICanvasMount>("UICanvasMount");
    world.insert_resource(acacia_window::Windows::from_primary(window()));
    world.insert_resource(window());
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    world
}

/// Mount a `CHILD_DOC` canvas at `#panel` of the `HOST_DOC` canvas `host`,
/// once a frame has mounted the host's document.
pub(super) fn mount_child(world: &mut World, host: Entity) -> Entity {
    let panel = world
        .resource::<UIDocumentStore>()
        .get(host)
        .and_then(|state| state.element_handle(world, "panel"))
        .expect("the host holds the panel");
    let child = world.spawn();
    world.add_component(child, overlay(CHILD_DOC));
    world.add_component(child, UICanvasMount::new(host, panel));
    child
}

/// The passes a mount is decided in, and the paint that follows them.
fn frame(world: &mut World) {
    ui_canvas_sync_system(world);
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_paint_system(world);
}

/// The batches `canvas`'s overlay entry draws.
fn entry_batches(world: &World, canvas: acacia_core::Entity) -> std::ops::Range<usize> {
    let list = world.resource::<UIOverlayDrawList>();
    let entry = list
        .entries
        .iter()
        .find(|entry| entry.entity == canvas)
        .expect("the canvas draws an entry");
    entry.batch_start..entry.batch_start + entry.batch_count
}

/// The index of every rect batch that draws a solid fill of `color`.
fn batches_filling(world: &World, color: [f32; 4]) -> Vec<usize> {
    let list = world.resource::<UIDrawList>();
    list.batches
        .iter()
        .enumerate()
        .filter(|(_, batch)| batch.kind == BatchKind::Rect)
        .filter(|(_, batch)| {
            let start = batch.instance_start as usize;
            let end = start + batch.instance_count as usize;
            list.rect_instances[start..end]
                .iter()
                .any(|rect| rect.color == color && rect.border_widths == [0.0; 4])
        })
        .map(|(index, _)| index)
        .collect()
}

/// Two hosts draw the same document, so each has a `#panel` at the same
/// place in its tree. The canvas mounted at the first host's panel is drawn
/// once, by the first host, and the second host draws its panel empty.
#[test]
fn a_mounted_canvas_is_drawn_only_by_the_host_it_names() {
    let mut world = paint_world();
    let first = world.spawn();
    world.add_component(first, overlay(HOST_DOC));
    let second = world.spawn();
    world.add_component(second, overlay(HOST_DOC));
    frame(&mut world);

    mount_child(&mut world, first);
    frame(&mut world);

    let drawn = batches_filling(&world, FILL);
    assert_eq!(drawn.len(), 1, "the mounted document is drawn once: {drawn:?}");
    assert!(
        entry_batches(&world, first).contains(&drawn[0]),
        "by the host it is mounted in"
    );
    assert!(
        !entry_batches(&world, second).contains(&drawn[0]),
        "and not by the other host"
    );
}

#[test]
fn mounted_canvases_receive_distinct_document_and_popup_layers() {
    let mut world = paint_world();
    let host = world.spawn();
    world.add_component(host, overlay(HOST_DOC));
    frame(&mut world);

    let child = mount_child(&mut world, host);
    frame(&mut world);

    let layers = world
        .resource::<UIDocumentStore>()
        .get(child)
        .and_then(|state| state.mount)
        .and_then(|mount| mount.layers)
        .expect("mounted canvas records its document and popup layers");
    assert_eq!(
        layers,
        acacia_ui_mount::systems::mount::MountLayers { document: 0, popups: 1 }
    );
}

/// How many times the listener was called.
#[derive(Clone, Default)]
struct Heard(Arc<Mutex<usize>>);

impl UIListenerCallback for Heard {
    fn call(&self, _world: &mut World, _call: UIListenerCall<'_>, _outcome: &mut UIDispatchOutcome) {
        *self.0.lock().unwrap() += 1;
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Engine
    }
}

/// Register `heard` as a passive listener for the end of a click on
/// `element` of `canvas`.
fn listen_for_clicks(world: &mut World, canvas: Entity, element: Entity, heard: &Heard) -> UIListenerId {
    with_canvas_mut(world, canvas, |world, state| {
        state
            .add_event_listener(
                world,
                element,
                "click",
                UIListenerOptions::default()
                    .with_capture(false)
                    .with_passive(true)
                    .with_once(false),
                Arc::new(heard.clone()),
            )
            .expect("the element takes the listener")
    })
}

/// Publish the end of a primary click on `element` of `canvas`.
fn click(world: &World, canvas: Entity, element: Entity) {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.resolve(world, element).expect("the element is live");
    let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
    let pointer = UIPointerFacts::new(UIPointerId::new(1), UIPointerType::Mouse)
        .with_button(UIPointerButton::Primary)
        .with_buttons(UIPointerButtons::NONE)
        .with_window_x(0.0)
        .with_window_y(0.0)
        .with_delta_x(0.0)
        .with_delta_y(0.0)
        .with_pressure(0.0)
        .with_click_count(1);
    assert!(UIActionSink::new(&mut queue).push_node(
        world,
        state,
        canvas,
        node,
        acacia_core::WindowId::PRIMARY,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        UIActionPayload::new(UIActionPayloadData::Pointer(pointer)),
    ));
}

/// Each paint draws the mounted canvas inside its host. The canvas keeps the
/// listener registered on it through every one of them, and a click
/// published on it after them reaches that listener, as on a canvas a window
/// holds.
#[test]
fn a_listener_on_a_mounted_canvas_outlives_paint_and_hears_its_clicks() {
    let mut world = paint_world();
    let heard = Heard::default();
    world.insert_resource(EngineEventQueue::new());
    let host = world.spawn();
    world.add_component(host, overlay(HOST_DOC));
    frame(&mut world);
    let child = mount_child(&mut world, host);
    frame(&mut world);

    let fill = world
        .resource::<UIDocumentStore>()
        .get(child)
        .and_then(|state| state.element_handle(&world, "fill"))
        .expect("the mounted canvas holds the fill");
    let listener = listen_for_clicks(&mut world, child, fill, &heard);
    frame(&mut world);
    frame(&mut world);

    assert!(
        UIDocumentStore::owns_listener(&world, child, fill, listener),
        "the listener's slot is still on the mounted canvas"
    );
    click(&world, child, fill);
    let (canvas, _, _) = dispatch_next(&mut world).expect("the click waits for its listener");
    assert_eq!(canvas, child);
    assert_eq!(*heard.0.lock().unwrap(), 1);
}

/// The platform id published for each semantic node of `canvas`, in tree
/// order.
fn accessibility_ids(world: &World, canvas: Entity) -> Vec<Option<acacia_window::WindowAccessibilityNodeId>> {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    state
        .semantics()
        .iter()
        .map(|node| accessibility::accessibility_node_id(&store, node.id))
        .collect()
}

/// The ids a platform reader knows a mounted canvas's elements by outlast the
/// paints that draw the canvas inside its host.
#[test]
fn a_mounted_canvas_keeps_its_accessibility_ids_across_paint() {
    let mut world = paint_world();
    world.insert_resource(acacia_window::WindowAccessibility::default());
    let host = world.spawn();
    world.add_component(host, overlay(HOST_DOC));
    frame(&mut world);
    let child = mount_child(&mut world, host);
    frame(&mut world);
    ui_semantics_system(&mut world);
    ui_accessibility_publish_system(&mut world);

    let published = accessibility_ids(&world, child);
    assert!(
        !published.is_empty() && published.iter().all(Option::is_some),
        "every semantic node of the mounted canvas is published: {published:?}"
    );
    frame(&mut world);
    frame(&mut world);
    assert_eq!(accessibility_ids(&world, child), published);
}
