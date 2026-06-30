use std::collections::HashMap;

use acacia_ecs::{Resource, World};
use acacia_loader::{AssetServer, BinaryAsset, CatalogEntry, HandleState};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_ui_text::{FontSystem, GlyphAtlas, GlyphKey, ShapedText};
use acacia_window::WindowId;

use crate::canvas_state::{UiDocumentStore, UiEvent, UiEventQueue, UiEventType, UiFontAssets};

mod canvas_sync;
mod gpu_upload;
mod input;
mod layout;
mod paint;
mod style;

#[cfg(test)]
use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};
#[cfg(test)]
use crate::canvas_state::UICanvasState;
#[cfg(test)]
use crate::dom::DomTree;
#[cfg(test)]
use crate::geometry_cache::GeometryCache;
#[cfg(test)]
use crate::integration::ResolvedUiImage;
#[cfg(test)]
use crate::{css_loader::ExternalStylesheet, transition};
#[cfg(test)]
use acacia_ui_layout::computed_to_taffy;
#[cfg(test)]
use acacia_ui_layout::LayoutTree;
#[cfg(test)]
use acacia_ui_paint::{
    BatchKind, PaintList, UiBatch, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList,
    UiTextInstance, UiWorldSpaceDrawList,
};
#[cfg(test)]
use acacia_ui_style::{Display, TextAlign};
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
use gpu_upload::{resolved_ui_image_instances_into, ui_image_keys_into};
pub use gpu_upload::{ui_gpu_upload_system, ui_gpu_upload_with_device};
#[cfg(test)]
use input::canvas_pointer_position;
pub use input::{
    canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window, ui_input_system,
};
pub use layout::ui_layout_system;
use layout::{
    authoring_screen_camera_target, canvas_layout_size, screen_camera_viewport_for_state,
    screen_camera_viewports_into, screen_space_rect, window_logical_sizes_into,
    window_scale_factors_into,
};
#[cfg(test)]
use layout::{canvas_viewport_size, text_measure_key, width_bucket};
#[cfg(test)]
use paint::line_text_offset_x;
pub use paint::ui_paint_system;
#[cfg(test)]
use std::collections::HashSet;
#[cfg(test)]
use style::resolve_styles_for_canvas;
pub(crate) use style::UiTransitionScratch;
pub use style::{
    ui_css_load_system, ui_css_restyle_system, ui_style_resolution_system, ui_transition_system,
};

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
// Text shaping
// ---------------------------------------------------------------------------

pub fn ui_font_asset_sync_system(world: &mut World) {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return;
    };
    let server_ptr: *const AssetServer = server;

    let loaded_fonts = {
        let Some(font_assets) = world.get_resource_mut::<UiFontAssets>() else {
            return;
        };
        let server = unsafe { &*server_ptr };

        if !font_assets.catalog_scanned {
            for asset_id in server.entry_ids_matching(is_font_entry) {
                font_assets
                    .handles
                    .entry(asset_id)
                    .or_insert_with(|| server.load::<BinaryAsset>(asset_id));
            }
            font_assets.catalog_scanned = true;
        }

        let mut loaded = Vec::new();
        for (id, handle) in font_assets.handles.iter() {
            if font_assets.registered.contains_key(id) || handle.state() != HandleState::Loaded {
                continue;
            }
            let Some(asset) = handle.get() else {
                continue;
            };
            font_assets.registered.insert(*id, true);
            loaded.push(asset.bytes.clone());
        }
        loaded
    };

    if loaded_fonts.is_empty() {
        return;
    }

    let Some(font_system) = world.get_resource_mut::<FontSystem>() else {
        return;
    };

    let mut changed = false;
    for bytes in loaded_fonts {
        changed |= font_system.register_font_data(bytes);
    }
    if !changed {
        return;
    }

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };
    mark_all_text_dirty(store);
}

fn is_font_entry(entry: &CatalogEntry) -> bool {
    entry.type_name == "BinaryAsset"
        && entry
            .keys
            .iter()
            .any(|key| matches!(asset_extension(key), Some("ttf" | "otf")))
}

fn asset_extension(key: &str) -> Option<&str> {
    key.split_once('#')
        .map_or(key, |(path, _)| path)
        .rsplit_once('.')
        .map(|(_, extension)| extension)
}

fn mark_all_text_dirty(store: &mut UiDocumentStore) {
    for (_entity, state) in store.iter_mut() {
        state.shaped_text.clear();
        state.shaped_text_keys.clear();
        state.shaped_text_atlas_keys.clear();
        state.geometry_cache.clear();
        for node in &mut state.dom.nodes {
            if node.text_content.is_some() {
                node.dirty.insert(DirtyFlags::PAINT_DIRTY);
                node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
            }
        }
    }
}

/// Glyph atlas population. Text wrapping/shaping is decided during layout (see
/// [`ui_layout_system`]); this system only guarantees that every glyph of every
/// currently-shaped text node has a region in the [`GlyphAtlas`] and up-to-date
/// UVs. It runs after layout so the shapes it consumes are at final widths.
pub fn ui_text_shaping_system(world: &mut World) {
    let Some(font_system) = world.get_resource_mut::<FontSystem>() else {
        return;
    };
    let font_system_ptr: *mut FontSystem = font_system;

    let Some(atlas) = world.get_resource_mut::<GlyphAtlas>() else {
        return;
    };
    let atlas_ptr: *mut GlyphAtlas = atlas;

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        let node_count = state.dom.nodes.len();
        for i in 0..node_count {
            let idx = i as u32;
            let node = &state.dom.nodes[i];
            if node.text_content.is_none() || !node.dirty.intersects(DirtyFlags::PAINT_DIRTY) {
                continue;
            }
            let font_size = node.computed_style.font_size;
            if let Some(shape_key) = state.shaped_text_keys.get(&idx) {
                if state.shaped_text_atlas_keys.get(&idx) == Some(shape_key) {
                    continue;
                }
            }
            let Some(shaped) = state.shaped_text.get_mut(&idx) else {
                continue;
            };
            // SAFETY: FontSystem, GlyphAtlas, and UiDocumentStore are disjoint
            // resources; nothing else borrows them for the body of this loop.
            let fs = unsafe { &mut *font_system_ptr };
            let atlas = unsafe { &mut *atlas_ptr };
            populate_glyph_uvs(shaped, fs, atlas, font_size);
            if let Some(shape_key) = state.shaped_text_keys.get(&idx) {
                state.shaped_text_atlas_keys.insert(idx, shape_key.clone());
            }
        }
    }
}

fn populate_glyph_uvs(
    shaped: &mut ShapedText,
    font_system: &mut FontSystem,
    atlas: &mut GlyphAtlas,
    font_size: f32,
) {
    for line in &shaped.lines {
        for glyph in &line.glyphs {
            let key = GlyphKey::new(glyph.font_id, glyph.glyph_id, font_size);
            let _ = atlas.get_or_insert(font_system, key, glyph.cache_key);
        }
    }

    let atlas_width = atlas.width().max(1) as f32;
    let atlas_height = atlas.height().max(1) as f32;
    for line in &mut shaped.lines {
        for glyph in &mut line.glyphs {
            let key = GlyphKey::new(glyph.font_id, glyph.glyph_id, font_size);
            let Some(region) = atlas.lookup(&key).copied() else {
                continue;
            };
            if region.width == 0 || region.height == 0 {
                continue;
            }
            glyph.uv_min = [
                region.x as f32 / atlas_width,
                region.y as f32 / atlas_height,
            ];
            glyph.uv_max = [
                (region.x as f32 + region.width as f32) / atlas_width,
                (region.y as f32 + region.height as f32) / atlas_height,
            ];
            glyph.x += region.left as f32;
            glyph.y -= region.top as f32;
            glyph.width = region.width as f32;
            glyph.height = region.height as f32;
        }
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
