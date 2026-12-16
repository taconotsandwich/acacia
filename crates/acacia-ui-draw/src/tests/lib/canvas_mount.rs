//! A canvas mounted at an element of another canvas is drawn by that host, in
//! the host's batches at the element, and by no other canvas drawing the
//! same document.

use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_ui_core::CompiledUIDocument;
use acacia_ui_mount::canvas::{RenderMode, UICanvas, UICanvasMount};

/// A host with one bordered, padded panel.
const HOST_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { position: absolute; left: 80px; top: 60px; width: 400px; height: 300px;
  box-sizing: border-box; padding: 10px; border-width: 2px; border-style: solid; border-color: #000000; }
</style></head><body><div id="panel"></div></body></html>"#;

/// A mounted document that fills its viewport in red.
const CHILD_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#fill { width: 100%; height: 100%; background-color: #ff0000; }
</style></head><body><div id="fill"></div></body></html>"#;

const FILL: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

fn loaded(markup: &str) -> Handle<CompiledUIDocument> {
    let handle = Handle::<CompiledUIDocument>::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(acacia_ui_mount::test_support::document(markup)));
    handle
}

fn overlay(markup: &str) -> UICanvas {
    UICanvas {
        document_id: loaded(markup),
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [800.0, 600.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock: None,
    }
}

fn window() -> WindowState {
    WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    }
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
    let first = world.spawn();
    world.add_component(first, overlay(HOST_DOC));
    let second = world.spawn();
    world.add_component(second, overlay(HOST_DOC));
    frame(&mut world);

    let panel = world
        .resource::<UIDocumentStore>()
        .get(first)
        .and_then(|state| state.element_handle("panel"))
        .expect("the host holds the panel");
    let child = world.spawn();
    world.add_component(child, overlay(CHILD_DOC));
    world.add_component(
        child,
        UICanvasMount {
            host: first,
            element: panel,
        },
    );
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
    let host = world.spawn();
    world.add_component(host, overlay(HOST_DOC));
    frame(&mut world);

    let panel = world
        .resource::<UIDocumentStore>()
        .get(host)
        .and_then(|state| state.element_handle("panel"))
        .expect("the host holds the panel");
    let child = world.spawn();
    world.add_component(child, overlay(CHILD_DOC));
    world.add_component(child, UICanvasMount { host, element: panel });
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
