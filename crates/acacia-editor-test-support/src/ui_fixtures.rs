use acacia_core::{AssetId, Entity};
use acacia_loader::Handle;

pub fn world_space_canvas(placement: Entity, world_size: [f32; 2], sort_order: i16) -> acacia_ui_mount::UICanvas {
    acacia_ui_mount::UICanvas {
        document: Handle::<acacia_ui_core::CompiledUiDocument>::new(AssetId::new()),
        mode: acacia_ui_mount::RenderMode::WorldSpace,
        scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_layer: 1,
        sort_order,
        target_camera: None,
        world_placement: Some(placement),
        reference_resolution: [1280.0, 720.0],
        screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.0,
        pixels_per_unit: 100.0,
        world_size,
        depth_test: false,
        face_camera: false,
        clock: None,
    }
}

pub fn screen_space_canvas(document: Handle<acacia_ui_core::CompiledUiDocument>) -> acacia_ui_mount::UICanvas {
    acacia_ui_mount::UICanvas {
        document,
        mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
        scale_mode: acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock: None,
    }
}

pub fn loaded_ui_document(source: &str) -> Handle<acacia_ui_core::CompiledUiDocument> {
    let document = crate::ui_documents::document(source);
    let handle = Handle::<acacia_ui_core::CompiledUiDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(document);
    handle
}

pub fn screen_camera_canvas(
    document: Handle<acacia_ui_core::CompiledUiDocument>,
    camera: acacia_core::Entity,
) -> acacia_ui_mount::UICanvas {
    acacia_ui_mount::UICanvas {
        document,
        mode: acacia_ui_mount::RenderMode::ScreenSpaceCamera,
        scale_mode: acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_layer: 1,
        sort_order: 0,
        target_camera: Some(camera),
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock: None,
    }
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
) -> acacia_ecs::Borrow<'_, acacia_ui_mount::MountedUiInstance> {
    let store = world
        .get_resource::<acacia_ui_mount::UiDocumentStore>()
        .expect("UI document store");
    acacia_ecs::Borrow::map(store, |store| store.get(entity).expect("mounted preview canvas"))
}

pub fn preview_dom_index(state: &acacia_ui_mount::MountedUiInstance, acacia_id: &str) -> u32 {
    state
        .resolve(
            state
                .element_handle(acacia_id)
                .expect("element present in compiled asset"),
        )
        .unwrap()
}

/// Normalized centre of an element's computed rect, in the same [0,1] texture
/// space the panel produces. The absolute rect is accumulated from taffy origins
/// root -> element (matching `hit_test_node`), then divided by the canvas layout
/// size; for both overlay and full-window screen-camera previews this equals the
/// fraction of the preview window the panel maps a click to.
pub fn preview_normalized_center(state: &acacia_ui_mount::MountedUiInstance, acacia_id: &str) -> [f32; 2] {
    let dom_index = preview_dom_index(state, acacia_id);
    let mut path = Vec::new();
    let mut cursor = Some(dom_index);
    while let Some(idx) = cursor {
        path.push(idx);
        cursor = state.view().parent(idx);
    }
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &idx in path.iter().rev() {
        if let Some(taffy_id) = state.nodes[idx as usize].taffy_node {
            let layout = state.layout_tree.layout(taffy_id);
            x += layout.x;
            y += layout.y;
            w = layout.width;
            h = layout.height;
        }
    }
    let [layout_w, layout_h] = state.last_layout_size.expect("layout size computed");
    [(x + w / 2.0) / layout_w, (y + h / 2.0) / layout_h]
}

pub const PREVIEW_PICK_FIXTURE: &str = concat!(
    "<html><body>",
    "<div data-acacia-id=\"alpha\" ",
    "style=\"position: absolute; left: 12px; top: 16px; width: 80px; height: 48px;\"></div>",
    "<div data-acacia-id=\"beta\" ",
    "style=\"position: absolute; left: 12px; top: 96px; width: 80px; height: 48px;\"></div>",
    "</body></html>"
);

/// Absolute layout rect `[x, y, width, height]` of an element, accumulated from
/// taffy origins root -> element, mirroring the production highlight derivation.
pub fn preview_element_rect(state: &acacia_ui_mount::MountedUiInstance, acacia_id: &str) -> [f32; 4] {
    let dom_index = preview_dom_index(state, acacia_id);
    let mut path = Vec::new();
    let mut cursor = Some(dom_index);
    while let Some(idx) = cursor {
        path.push(idx);
        cursor = state.dom().nodes[idx as usize].parent;
    }
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &idx in path.iter().rev() {
        if let Some(taffy_id) = state.nodes[idx as usize].taffy_node {
            let layout = state.layout_tree.layout(taffy_id);
            x += layout.x;
            y += layout.y;
            w = layout.width;
            h = layout.height;
        }
    }
    [x, y, w, h]
}

pub fn approx4(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}

pub fn approx2(a: [f32; 2], b: [f32; 2]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}
