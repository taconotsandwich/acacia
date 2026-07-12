use std::collections::HashMap;

use acacia_ecs::{Resource, World};
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_window::WindowId;

use crate::canvas_state::{UiEvent, UiEventQueue, UiEventType};
use crate::dom::DomTree;

mod canvas_sync;
mod controls;
mod gpu_upload;
mod input;
mod layout;
mod paint;
mod style;
mod text;

fn for_each_child_in_paint_order(dom: &DomTree, parent: u32, mut visit: impl FnMut(u32)) {
    let children = &dom.nodes[parent as usize].children;
    let Some(&first) = children.first() else {
        return;
    };
    let first_order = dom.nodes[first as usize]
        .computed_style
        .z_index
        .paint_order();
    if children.iter().skip(1).all(|child| {
        dom.nodes[*child as usize]
            .computed_style
            .z_index
            .paint_order()
            == first_order
    }) {
        for &child in children {
            visit(child);
        }
        return;
    }

    let mut ordered = children.clone();
    ordered.sort_by_key(|child| {
        dom.nodes[*child as usize]
            .computed_style
            .z_index
            .paint_order()
    });
    for child in ordered {
        visit(child);
    }
}

#[cfg(test)]
use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};
#[cfg(test)]
use crate::canvas_state::{UICanvasState, UiDocumentStore, UiFontAssets};
#[cfg(test)]
use crate::geometry_cache::{GeometryCache, NodeGeometry};
#[cfg(test)]
use crate::integration::ResolvedUiImage;
#[cfg(test)]
use crate::{css_loader::ExternalStylesheet, transition};
#[cfg(test)]
use acacia_loader::AssetServer;
#[cfg(test)]
use acacia_ui_layout::{computed_to_taffy, DirtyFlags, LayoutTree};
#[cfg(test)]
use acacia_ui_paint::{
    BatchKind, PaintList, UiBatch, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList,
    UiTextInstance, UiWorldSpaceDrawList,
};
#[cfg(test)]
use acacia_ui_style::{Display, TextAlign};
#[cfg(test)]
use acacia_ui_text::{FontSystem, GlyphAtlas, ShapedText};
#[cfg(test)]
use acacia_window::{WindowState, PRIMARY_WINDOW_ID};
use canvas_sync::mark_canvas_layout_dirty;
#[cfg(test)]
use canvas_sync::resolve_css_href;
#[cfg(test)]
use canvas_sync::UiCanvasSyncScratch;
pub use canvas_sync::{
    build_canvas_state_from_doc, replace_canvas_state_document, ui_canvas_sync_system,
};
#[cfg(test)]
use gpu_upload::{nine_slice_instance_uvs, ordinary_image_resolution};
#[cfg(test)]
use gpu_upload::{resolved_ui_image_instances_into, ui_image_keys_into};
pub use gpu_upload::{ui_gpu_upload_system, ui_gpu_upload_with_device};
#[cfg(test)]
use input::canvas_pointer_position;
pub use input::{
    canvas_position_from_window, dispatch_ui_canvas_input, hit_test_canvas_at,
    hit_test_canvas_from_window, ui_input_system, UiCanvasInputFrame, UiTextEditKeys,
};
pub use layout::ui_layout_system;
use layout::{
    authoring_screen_camera_target, canvas_layout_size, screen_camera_viewport_for_state,
    screen_camera_viewports_into, screen_space_rect, window_logical_sizes_into,
    window_scale_factors_into,
};
#[cfg(test)]
use layout::{canvas_viewport_size, text_measure_key, width_bucket};
pub use paint::ui_paint_system;
#[cfg(test)]
use paint::{build_nine_slice, line_text_offset_x};
#[cfg(test)]
use std::collections::HashSet;
pub(crate) use style::UiTransitionScratch;
#[cfg(test)]
use style::{resolve_styles_for_canvas, tick_transitions_for_canvas};
pub use style::{
    ui_css_load_system, ui_css_restyle_system, ui_style_resolution_system, ui_transition_system,
};
pub use text::{ui_font_asset_sync_system, ui_text_shaping_system};

/// Begin a new UI event frame. Consumers can read the previous frame's queue
/// during earlier phases; LateUpdate then clears it before canvas sync and
/// input enqueue this frame's mounted/pointer events.
pub fn ui_event_queue_begin_frame_system(world: &mut World) {
    if let Some(queue) = world.get_resource_mut::<UiEventQueue>() {
        queue.events.clear();
    }
}

#[derive(Default, Clone)]
pub struct UiFrameContext {
    window_sizes: HashMap<WindowId, (f32, f32)>,
    window_scales: HashMap<WindowId, f32>,
    camera_viewports: HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
    authoring_preview: Option<UiScreenCameraAuthoringPreview>,
}

impl Resource for UiFrameContext {}

impl UiFrameContext {
    fn rebuild(&mut self, world: &World) {
        window_logical_sizes_into(world, &mut self.window_sizes);
        window_scale_factors_into(world, &mut self.window_scales);
        screen_camera_viewports_into(world, &mut self.camera_viewports);
        self.authoring_preview = world
            .get_resource::<UiScreenCameraAuthoringPreview>()
            .cloned();
    }

    fn from_world(world: &World) -> Self {
        let mut context = Self::default();
        context.rebuild(world);
        context
    }
}

pub fn ui_frame_context_system(world: &mut World) {
    let mut context = world
        .remove_resource::<UiFrameContext>()
        .unwrap_or_default();
    context.rebuild(world);
    world.insert_resource(context);
}

pub(super) fn ui_frame_context_ptr(
    world: &World,
    fallback: &mut Option<UiFrameContext>,
) -> *const UiFrameContext {
    if let Some(context) = world.get_resource::<UiFrameContext>() {
        context as *const UiFrameContext
    } else {
        *fallback = Some(UiFrameContext::from_world(world));
        fallback.as_ref().expect("fallback was just inserted") as *const UiFrameContext
    }
}

// ---------------------------------------------------------------------------
// Input: hit-test mouse against layout rects, update pseudo-state
// ---------------------------------------------------------------------------

pub(super) fn push_ui_event(
    event_queue: *mut UiEventQueue,
    event_type: UiEventType,
    canvas: acacia_core::Entity,
    dom_index: u32,
    position: [f32; 2],
    delta: [f32; 2],
    button: u8,
) {
    if event_queue.is_null() {
        return;
    }
    unsafe {
        (*event_queue).push(UiEvent {
            event_type,
            canvas,
            dom_index,
            position,
            delta,
            button,
        });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "systems/tests/stacking.rs"]
mod stacking_tests;
