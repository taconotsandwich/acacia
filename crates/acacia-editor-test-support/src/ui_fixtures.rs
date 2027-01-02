use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_loader::Handle;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

pub fn world_space_canvas(placement: Entity, world_size: [f32; 2], sort_order: SortOrder) -> acacia_ui_mount::UICanvas {
    acacia_ui_mount::UICanvas::default()
        .with_document_id_handle(Handle::<acacia_node::NodeAsset>::new(AssetId::new()))
        .with_mode(acacia_ui_mount::RenderMode::WorldSpace)
        .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
        .with_target_window(acacia_core::WindowId::PRIMARY)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(sort_order)
        .with_world_placement(Some(acacia_ui_mount::engine::world_placement_from_entity_unchecked(
            placement,
        )))
        .with_reference_resolution(Vector2::new(1280.0, 720.0))
        .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.0)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::from_array(world_size))
        .with_depth_test(false)
        .with_face_camera(false)
}

pub fn screen_space_canvas(document: Handle<acacia_node::NodeAsset>) -> acacia_ui_mount::UICanvas {
    acacia_ui_mount::UICanvas::default()
        .with_document_id_handle(document)
        .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize)
        .with_target_window(acacia_core::WindowId::PRIMARY)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(960.0, 540.0))
        .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}

pub fn loaded_ui_document(source: &str) -> Handle<acacia_node::NodeAsset> {
    let document = crate::ui_documents::document(source);
    let handle = Handle::<acacia_node::NodeAsset>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, document);
    handle
}

pub fn screen_camera_canvas(
    document: Handle<acacia_node::NodeAsset>,
    camera: acacia_core::Entity,
) -> acacia_ui_mount::UICanvas {
    let mut canvas = acacia_ui_mount::UICanvas::default()
        .with_document_id_handle(document)
        .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceCamera)
        .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize)
        .with_target_window(acacia_core::WindowId::PRIMARY)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(960.0, 540.0))
        .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false);
    acacia_ui_mount::engine::set_canvas_target_camera(&mut canvas, Some(camera));
    canvas
}

/// Drive the UI subsystems that the real preview render ticks each frame, in the
/// plugin's schedule order, so the canvas mounts, styles resolve, and taffy runs
/// against the preview window -- leaving a computed layout the hit-test can read.
pub fn drive_preview_ui_systems(world: &mut acacia_ecs::World) {
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(world);
    acacia_ui_mount::systems::style::ui_style_resolution_system(world);
    acacia_ui_mount::systems::ui_frame_context_system(world);
    acacia_ui_mount::systems::layout::ui_layout_system(world);
}

pub fn preview_canvas_state(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> acacia_ecs::Borrow<'_, acacia_ui_mount::MountedUIInstance> {
    let store = world
        .get_resource::<acacia_ui_mount::UIDocumentStore>()
        .expect("UI document store");
    acacia_ecs::Borrow::map(store, |store| store.get(entity).expect("mounted preview canvas"))
}

pub fn preview_dom_index(
    world: &acacia_ecs::World,
    state: &acacia_ui_mount::MountedUIInstance,
    acacia_id: &str,
) -> Entity {
    state
        .resolve(
            world,
            state
                .element_handle(world, acacia_id)
                .expect("element present in compiled asset"),
        )
        .unwrap()
}

/// Normalized centre of an element's computed rect, in the same `[0, 1]` texture
/// space the panel produces.
pub fn preview_normalized_center(
    world: &acacia_ecs::World,
    state: &acacia_ui_mount::MountedUIInstance,
    acacia_id: &str,
) -> [f32; 2] {
    let [x, y, w, h] = preview_element_rect(world, state, acacia_id);
    let [layout_w, layout_h] = state.last_layout_size.expect("layout size computed");
    [(x + w / 2.0) / layout_w, (y + h / 2.0) / layout_h]
}

pub const PREVIEW_PICK_FIXTURE: &str = concat!(
    "<!DOCTYPE html><html><body>",
    "<div acacia-id=\"alpha\" ",
    "style=\"position: absolute; left: 12px; top: 16px; width: 80px; height: 48px;\"></div>",
    "<div acacia-id=\"beta\" ",
    "style=\"position: absolute; left: 12px; top: 96px; width: 80px; height: 48px;\"></div>",
    "</body></html>"
);

/// Absolute layout rect `[x, y, width, height]` of an element, mirroring the
/// production highlight derivation in `selection_highlight_rect`.
pub fn preview_element_rect(
    world: &acacia_ecs::World,
    state: &acacia_ui_mount::MountedUIInstance,
    acacia_id: &str,
) -> [f32; 4] {
    let dom_index = preview_dom_index(world, state, acacia_id);
    let rect = state.layout_rect(world, dom_index).expect("element has a layout rect");
    [rect.x(), rect.y(), rect.width(), rect.height()]
}

pub fn approx4(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}

pub fn approx2(a: [f32; 2], b: [f32; 2]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}
