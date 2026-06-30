use std::collections::{hash_map::Entry, HashMap};

use acacia_ecs::{Resource, World};
use acacia_loader::{AssetServer, BinaryAsset, CatalogEntry, HandleState};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiScreenCameraAuthoringPreview, UiScreenCameraAuthoringTarget};
use acacia_ui_style::ComputedStyle;
use acacia_ui_text::{FontSystem, GlyphAtlas, GlyphKey, ShapedText, TextShaper};
use acacia_window::{WindowId, WindowState, Windows, PRIMARY_WINDOW_ID};

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};
use crate::canvas_state::{
    TextMeasureKey, UICanvasState, UiDocumentStore, UiEvent, UiEventQueue, UiEventType,
    UiFontAssets,
};
use crate::dom::DomTree;

mod canvas_sync;
mod gpu_upload;
mod input;
mod paint;
mod style;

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
// Layout: run Taffy at the current viewport size
// ---------------------------------------------------------------------------

pub fn ui_layout_system(world: &mut World) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);

    // Text leaves shape themselves during layout via taffy's measure hook, so
    // the layout system borrows the FontSystem. It may be absent (e.g. before
    // the text subsystem is installed), in which case the measure closure
    // falls back to a font-less placeholder size.
    let font_system_ptr: *mut FontSystem = world
        .get_resource_mut::<FontSystem>()
        .map(|fs| fs as *mut FontSystem)
        .unwrap_or(std::ptr::null_mut());

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };
    let frame_context = unsafe { &*frame_context_ptr };
    for (_entity, state) in store.iter_mut() {
        let Some((vp_w, vp_h)) = canvas_viewport_size(
            state,
            &frame_context.window_sizes,
            frame_context.authoring_preview.as_ref(),
            &frame_context.camera_viewports,
        ) else {
            continue;
        };
        let (canvas_w, canvas_h) = canvas_layout_size(state, vp_w, vp_h);
        if layout_size_changed(state.last_layout_size, canvas_w, canvas_h) {
            mark_canvas_layout_dirty(state);
            state.last_layout_size = Some([canvas_w, canvas_h]);
        }
        let has_dirty = state
            .dom
            .nodes
            .iter()
            .any(|n| n.dirty.intersects(DirtyFlags::LAYOUT_DIRTY));
        if !has_dirty {
            continue;
        }

        // Run taffy, shaping text leaves on demand at the width taffy probes.
        // SAFETY: FontSystem and UiDocumentStore are disjoint resources; the
        // closure only touches the borrowed `state` plus the font system,
        // which do not alias.
        let UICanvasState {
            dom,
            layout_tree,
            measure_cache,
            ..
        } = state;
        layout_tree.compute_with_measure(
            canvas_w,
            canvas_h,
            |known, available, _id, ctx, _style| {
                measure_text_node(dom, measure_cache, font_system_ptr, known, available, ctx)
            },
        );

        // After layout settles, ensure every text node has a shaped result at
        // its FINAL layout width (taffy may have probed a different candidate
        // width than the width the node ended up with).
        reshape_text_at_final_widths(state, font_system_ptr);

        state.geometry_cache.clear();
        // When the font system was unavailable, text leaves only got a
        // placeholder size. Keep those text nodes LAYOUT_DIRTY so layout +
        // measure rerun once the font resource arrives; everything else clears.
        let font_missing = font_system_ptr.is_null();
        for node in &mut state.dom.nodes {
            let keep_dirty = font_missing && node.text_content.is_some();
            if node.dirty.intersects(DirtyFlags::LAYOUT_DIRTY) && !keep_dirty {
                node.dirty.remove(DirtyFlags::LAYOUT_DIRTY);
            }
            node.dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
    }
}

fn layout_size_changed(last: Option<[f32; 2]>, width: f32, height: f32) -> bool {
    match last {
        Some([last_width, last_height]) => {
            (last_width - width).abs() > f32::EPSILON || (last_height - height).abs() > f32::EPSILON
        }
        None => true,
    }
}

/// Round a candidate width to the nearest pixel for measure-cache keying.
/// 1px granularity keeps the cache small while staying visually exact (sub-pixel
/// wrap-width differences do not change line breaks).
fn width_bucket(width: f32) -> u32 {
    width.round().max(0.0) as u32
}

fn text_measure_key(
    node_index: u32,
    width_bucket: u32,
    text: &str,
    style: &ComputedStyle,
) -> TextMeasureKey {
    TextMeasureKey {
        node_index,
        width_bucket,
        text: text.to_string(),
        font_family: style.font_family.clone(),
        font_size_bits: style.font_size.to_bits(),
        font_weight: style.font_weight,
        line_height_bits: style.line_height.to_bits(),
    }
}

/// taffy measure hook for a single leaf. Text leaves shape at the candidate
/// width and report their intrinsic size; everything else reports `ZERO` so
/// taffy uses the node's own style.
///
/// The candidate width is `known.width` if taffy has already resolved it,
/// otherwise the definite `available.width`, otherwise unbounded.
#[allow(clippy::too_many_arguments)]
fn measure_text_node(
    dom: &DomTree,
    measure_cache: &mut HashMap<TextMeasureKey, ShapedText>,
    font_system_ptr: *mut FontSystem,
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    ctx: Option<&mut acacia_ui_layout::UiNodeData>,
) -> taffy::Size<f32> {
    let Some(ctx) = ctx else {
        return taffy::Size::ZERO;
    };
    let idx = ctx.dom_index;
    let node = &dom.nodes[idx as usize];
    let Some(text) = node.text_content.as_deref() else {
        return taffy::Size::ZERO;
    };

    let font_size = node.computed_style.font_size;
    let line_height = node.computed_style.line_height * font_size;

    // Resolve the width taffy wants us to wrap at.
    let max_width = known.width.unwrap_or(match available.width {
        taffy::AvailableSpace::Definite(w) => w,
        taffy::AvailableSpace::MinContent => 0.0,
        taffy::AvailableSpace::MaxContent => f32::INFINITY,
    });

    // Font not available yet: report a placeholder (no width, one line tall)
    // so layout can still run. The node is re-measured once the font arrives.
    if font_system_ptr.is_null() {
        return taffy::Size {
            width: 0.0,
            height: line_height,
        };
    }

    let bucket = width_bucket(max_width);
    let key = text_measure_key(idx, bucket, text, &node.computed_style);
    let shaped = match measure_cache.entry(key) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            // SAFETY: FontSystem and UiDocumentStore are disjoint resources; the
            // layout system holds no other live borrow of the font system.
            let fs = unsafe { &mut *font_system_ptr };
            entry.insert(shape_node_text(fs, &node.computed_style, text, max_width))
        }
    };
    let size = taffy::Size {
        width: shaped.width.max(0.0),
        height: shaped.height.max(0.0),
    };
    size
}

/// Shape `text` for a node at `max_width`. Produces a raw shape (correct
/// `width`/`height` and per-glyph advances); glyph atlas regions and UVs are
/// resolved separately by [`ui_text_shaping_system`] on the final shape, so
/// this must not bake in atlas offsets. Shared by the measure hook and the
/// post-layout final-width reshape.
fn shape_node_text(
    font_system: &mut FontSystem,
    style: &ComputedStyle,
    text: &str,
    max_width: f32,
) -> ShapedText {
    let font_size = style.font_size;
    let line_height = style.line_height * font_size;
    let family = style.font_family.clone();
    let weight = style.font_weight;
    let mut shaper = TextShaper::new(font_system, font_size, line_height);
    let family_ref = if family == "sans-serif" {
        None
    } else {
        Some(family.as_str())
    };
    shaper.shape(font_system, text, family_ref, Some(weight), max_width)
}

/// After layout settles, reshape any text node whose final layout width differs
/// from the width it was last shaped at, so the stored (paint-facing) shape
/// wraps at the node's actual box width.
fn reshape_text_at_final_widths(state: &mut UICanvasState, font_system_ptr: *mut FontSystem) {
    if font_system_ptr.is_null() {
        return;
    }
    for i in 0..state.dom.nodes.len() {
        let idx = i as u32;
        let Some(taffy_id) = state.dom.nodes[i].taffy_node else {
            continue;
        };
        let Some(text) = state.dom.nodes[i].text_content.clone() else {
            continue;
        };
        let final_width = state.layout_tree.layout(taffy_id).width;
        let bucket = width_bucket(final_width);
        let key = text_measure_key(idx, bucket, &text, &state.dom.nodes[i].computed_style);
        if state.shaped_text_keys.get(&idx) == Some(&key) {
            continue;
        }
        if let Some(shaped) = state.measure_cache.get(&key) {
            // Already shaped at this width during measurement; reuse it.
            state.shaped_text_keys.insert(idx, key);
            state.shaped_text_atlas_keys.remove(&idx);
            state.shaped_text.insert(idx, shaped.clone());
            continue;
        }
        // SAFETY: FontSystem and UiDocumentStore are disjoint resources held
        // only by this system for the duration of the call.
        let fs = unsafe { &mut *font_system_ptr };
        let shaped = shape_node_text(fs, &state.dom.nodes[i].computed_style, &text, final_width);
        state.measure_cache.insert(key.clone(), shaped.clone());
        state.shaped_text_keys.insert(idx, key);
        state.shaped_text_atlas_keys.remove(&idx);
        state.shaped_text.insert(idx, shaped);
    }
}

fn logical_size_from_window_state(ws: &WindowState) -> (f32, f32) {
    let scale = (ws.scale_factor as f32).max(0.0001);
    (
        (ws.width as f32 / scale).max(1.0),
        (ws.height as f32 / scale).max(1.0),
    )
}

fn window_logical_sizes_into(world: &World, sizes: &mut HashMap<WindowId, (f32, f32)>) {
    sizes.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                sizes.insert(id, logical_size_from_window_state(state));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        sizes.insert(PRIMARY_WINDOW_ID, logical_size_from_window_state(ws));
    }
    if sizes.is_empty() {
        sizes.insert(PRIMARY_WINDOW_ID, (1920.0, 1080.0));
    }
}

fn window_scale_factors_into(world: &World, scales: &mut HashMap<WindowId, f32>) {
    scales.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                scales.insert(id, (state.scale_factor as f32).max(0.0001));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        scales.insert(PRIMARY_WINDOW_ID, (ws.scale_factor as f32).max(0.0001));
    }
}

pub(super) fn authoring_screen_camera_target(
    state: &UICanvasState,
    preview: Option<&UiScreenCameraAuthoringPreview>,
) -> Option<UiScreenCameraAuthoringTarget> {
    match state.render_mode {
        crate::canvas::RenderMode::ScreenSpaceOverlay => {
            preview.and_then(|preview| preview.main_target)
        }
        crate::canvas::RenderMode::ScreenSpaceCamera => {
            preview.and_then(|preview| preview.target_for(state.target_camera))
        }
        crate::canvas::RenderMode::WorldSpace => None,
    }
}

fn screen_camera_viewports_into(
    world: &World,
    viewports: &mut HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) {
    acacia_render::collect_camera_viewports(world, viewports);
}

fn camera_viewport_to_array(viewport: acacia_render::CameraViewport) -> [f32; 4] {
    let viewport = viewport.sanitized();
    [viewport.x, viewport.y, viewport.width, viewport.height]
}

pub(super) fn screen_camera_viewport_for_state(
    state: &UICanvasState,
    viewports: &HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) -> Option<[f32; 4]> {
    if state.render_mode != crate::canvas::RenderMode::ScreenSpaceCamera {
        return None;
    }
    state.target_camera.and_then(|target| {
        viewports
            .get(&target)
            .copied()
            .map(camera_viewport_to_array)
    })
}

fn canvas_viewport_size(
    state: &UICanvasState,
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
    camera_viewports: &HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) -> Option<(f32, f32)> {
    if let Some(target) = authoring_screen_camera_target(state, preview) {
        return Some(target.logical_target_size());
    }
    let (width, height) = sizes.get(&state.target_window).copied()?;
    if let Some([_, _, vp_width, vp_height]) =
        screen_camera_viewport_for_state(state, camera_viewports)
    {
        return Some(((width * vp_width).max(1.0), (height * vp_height).max(1.0)));
    }
    Some((width, height))
}

pub(super) fn canvas_layout_size(
    state: &UICanvasState,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32) {
    match state.render_mode {
        crate::canvas::RenderMode::WorldSpace => (
            (state.world_size[0] * state.pixels_per_unit).max(1.0),
            (state.world_size[1] * state.pixels_per_unit).max(1.0),
        ),
        crate::canvas::RenderMode::ScreenSpaceOverlay
        | crate::canvas::RenderMode::ScreenSpaceCamera => match state.scale_mode {
            CanvasScaleMode::ConstantPixelSize => (viewport_width, viewport_height),
            CanvasScaleMode::ScaleWithScreenSize => {
                scale_with_screen_size_canvas_size(state, viewport_width, viewport_height)
            }
        },
    }
}

fn scale_with_screen_size_canvas_size(
    state: &UICanvasState,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32) {
    let reference_width = state.reference_resolution[0].max(1.0);
    let reference_height = state.reference_resolution[1].max(1.0);
    let width_scale = (viewport_width / reference_width).max(0.0001);
    let height_scale = (viewport_height / reference_height).max(0.0001);
    let scale = match state.screen_match_mode {
        CanvasScreenMatchMode::MatchWidthOrHeight => {
            let match_height = state.match_width_or_height.clamp(0.0, 1.0);
            let log_width = width_scale.ln();
            let log_height = height_scale.ln();
            ((1.0 - match_height) * log_width + match_height * log_height)
                .exp()
                .max(0.0001)
        }
        CanvasScreenMatchMode::Expand => width_scale.min(height_scale),
        CanvasScreenMatchMode::Shrink => width_scale.max(height_scale),
    };
    (
        (viewport_width / scale).max(1.0),
        (viewport_height / scale).max(1.0),
    )
}

pub(super) fn screen_space_rect(
    state: &UICanvasState,
    viewport_width: f32,
    viewport_height: f32,
    scale_factor: f32,
    authoring_rect: Option<[u32; 4]>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[u32; 4]> {
    if let Some([x, y, width, height]) = authoring_rect {
        return (width > 0 && height > 0).then_some([x, y, width, height]);
    }
    if state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera {
        return runtime_viewport.map(|[x, y, width, height]| {
            [
                (x * viewport_width * scale_factor).round().max(0.0) as u32,
                (y * viewport_height * scale_factor).round().max(0.0) as u32,
                (width * viewport_width * scale_factor).round().max(1.0) as u32,
                (height * viewport_height * scale_factor).round().max(1.0) as u32,
            ]
        });
    }
    None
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
