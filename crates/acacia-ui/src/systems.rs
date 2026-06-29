use std::collections::{hash_map::Entry, HashMap, HashSet};

use acacia_app::Time;
use acacia_ecs::{Resource, World};
use acacia_image::Image;
use acacia_loader::{AssetServer, BinaryAsset, CatalogEntry, HandleState};
#[cfg(feature = "render2d-assets")]
use acacia_render2d::{Sprite, TextureAtlas};
use acacia_ui_layout::{computed_to_taffy, DirtyFlags, LayoutTree};
use acacia_ui_paint::{
    BatchKind, PaintList, UiBatch, UiCanvasDrawEntry, UiDrawList, UiGpuBuffers, UiImageInstance,
    UiOverlayDrawList, UiPainter, UiPipelineRes, UiRectInstance, UiScreenCameraAuthoringPreview,
    UiScreenCameraAuthoringTarget, UiScreenCameraDrawList, UiShadowInstance, UiTextInstance,
    UiWorldSpaceDrawList,
};
use acacia_ui_style::{
    ComputedStyle, Display, LengthPercentage, Overflow, StyleResolver, TextAlign,
};
use acacia_ui_text::{FontSystem, GlyphAtlas, GlyphKey, ShapedText, TextShaper};
use acacia_window::{WindowId, WindowState, Windows, PRIMARY_WINDOW_ID};
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::transition;

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode, UICanvas};
use crate::canvas_state::{
    TextMeasureKey, UICanvasState, UiDocumentAssets, UiDocumentStore, UiEvent, UiEventQueue,
    UiEventType, UiFontAssets,
};
use crate::css_loader::ExternalStylesheet;
use crate::dom::{DomNode, DomTree};
use crate::geometry_cache::{GeometryCache, NodeGeometry};

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.extend(source.drain(..));
    drained
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ResolvedUiImage {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
}

#[derive(Default, Clone)]
pub struct UiFrameContext {
    window_sizes: HashMap<WindowId, (f32, f32)>,
    window_scales: HashMap<WindowId, f32>,
    camera_viewports: HashMap<acacia_core::Entity, [f32; 4]>,
    authoring_preview: Option<UiScreenCameraAuthoringPreview>,
}

impl Resource for UiFrameContext {}

#[derive(Default)]
struct UiGpuUploadScratch {
    image_keys: Vec<String>,
    image_key_seen: HashSet<String>,
    resolved_image_uvs: HashMap<String, ResolvedUiImage>,
    screen_view_matrices: Vec<(usize, [f32; 2])>,
    resolved_image_instances: Vec<UiTextInstance>,
}

impl Resource for UiGpuUploadScratch {}

#[derive(Default)]
struct UiCanvasSyncScratch {
    active_entities: HashSet<acacia_core::Entity>,
    stale_entities: Vec<acacia_core::Entity>,
}

impl Resource for UiCanvasSyncScratch {}

#[derive(Default)]
pub(crate) struct UiTransitionScratch {
    empty_nodes: Vec<u32>,
}

impl Resource for UiTransitionScratch {}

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

fn ui_frame_context_ptr(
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
// Canvas sync: bridges UICanvas entities -> UiDocumentStore
// ---------------------------------------------------------------------------

pub fn ui_canvas_sync_system(world: &mut World) {
    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };
    let store_ptr: *mut UiDocumentStore = store;
    let event_queue_ptr = world
        .get_resource_mut::<UiEventQueue>()
        .map(|queue| queue as *mut UiEventQueue)
        .unwrap_or(std::ptr::null_mut());

    let assets_ptr: *const UiDocumentAssets = match world.get_resource::<UiDocumentAssets>() {
        Some(a) => a as *const UiDocumentAssets,
        None => std::ptr::null(),
    };

    let server_ptr: *const AssetServer = match world.get_resource::<AssetServer>() {
        Some(s) => s as *const AssetServer,
        None => std::ptr::null(),
    };

    let mut scratch = world
        .remove_resource::<UiCanvasSyncScratch>()
        .unwrap_or_default();
    scratch.active_entities.clear();
    scratch.stale_entities.clear();

    world.query_each::<(acacia_core::Entity, &UICanvas), ()>(|(entity, canvas)| {
        scratch.active_entities.insert(entity);

        // SAFETY: UiDocumentStore and UICanvas component storage are disjoint
        let store = unsafe { &mut *store_ptr };
        if let Some(state) = store.get_mut(entity) {
            let old_mode = state.render_mode;
            let old_scale_mode = state.scale_mode;
            let old_target_window = state.target_window;
            let old_reference_resolution = state.reference_resolution;
            let old_screen_match_mode = state.screen_match_mode;
            let old_match_width_or_height = state.match_width_or_height;
            let old_pixels_per_unit = state.pixels_per_unit;
            let old_world_size = state.world_size;
            let old_world_placement = state.world_placement;
            state.render_mode = canvas.mode;
            state.scale_mode = canvas.scale_mode;
            state.target_window = canvas.target_window;
            state.sort_order = canvas.sort_order;
            state.target_camera = canvas.target_camera;
            state.world_placement = canvas.world_placement;
            state.reference_resolution = canvas.reference_resolution;
            state.screen_match_mode = canvas.screen_match_mode;
            state.match_width_or_height = canvas.match_width_or_height;
            state.pixels_per_unit = canvas.pixels_per_unit;
            state.world_size = canvas.world_size;
            state.depth_test = canvas.depth_test;
            state.face_camera = canvas.face_camera;
            if old_mode != state.render_mode
                || old_scale_mode != state.scale_mode
                || old_target_window != state.target_window
                || old_reference_resolution != state.reference_resolution
                || old_screen_match_mode != state.screen_match_mode
                || old_match_width_or_height != state.match_width_or_height
                || old_pixels_per_unit != state.pixels_per_unit
                || old_world_size != state.world_size
                || old_world_placement != state.world_placement
            {
                mark_canvas_layout_dirty(state);
            }
            return;
        }

        // If the handle hasn't been loaded yet, try to populate it from the
        // pre-loaded UiDocumentAssets cache.
        let cached_document = if canvas.document.get().is_none() && !assets_ptr.is_null() {
            // SAFETY: UiDocumentAssets is a separate resource from the
            // component storage being queried.
            let assets = unsafe { &*assets_ptr };
            assets.get(canvas.document.id()).cloned()
        } else {
            None
        };

        if let Some(doc) = cached_document.as_ref() {
            if canvas.document.state() == acacia_loader::HandleState::NotLoaded {
                canvas.document.set_loading();
                canvas.document.set_loaded(crate::document::UIDocument {
                    dom: doc.dom.clone(),
                    stylesheets: doc.stylesheets.clone(),
                    css_hrefs: doc.css_hrefs.clone(),
                });
            }
        }

        let loaded_document = canvas.document.get();
        let document = loaded_document
            .as_deref()
            .or_else(|| cached_document.as_deref());
        if let Some(doc) = document {
            // The document's own catalog key anchors relative `<link>` hrefs.
            // SAFETY: AssetServer is a separate resource from the queried
            // component storage.
            let document_key = if server_ptr.is_null() {
                None
            } else {
                unsafe { &*server_ptr }.id_to_path(canvas.document.id())
            };
            let state = build_canvas_state_from_doc(
                doc,
                document_key.as_deref(),
                canvas.mode,
                canvas.scale_mode,
                canvas.target_window,
                canvas.sort_order,
                canvas.target_camera,
                canvas.world_placement,
                canvas.reference_resolution,
                canvas.screen_match_mode,
                canvas.match_width_or_height,
                canvas.pixels_per_unit,
                canvas.world_size,
                canvas.depth_test,
                canvas.face_camera,
            );
            push_ui_event(
                event_queue_ptr,
                UiEventType::Mounted,
                entity,
                state.dom.root,
                [0.0, 0.0],
                [0.0, 0.0],
                0,
            );
            store.insert(entity, state);
        }
    });

    // SAFETY: query borrow has ended
    let store = unsafe { &mut *store_ptr };
    scratch
        .stale_entities
        .extend(store.iter().map(|(&entity, _)| entity));
    for entity in scratch.stale_entities.drain(..) {
        if scratch.active_entities.contains(&entity) {
            continue;
        }
        if let Some(state) = store.remove(entity) {
            push_ui_event(
                event_queue_ptr,
                UiEventType::Unmounted,
                entity,
                state.dom.root,
                [0.0, 0.0],
                [0.0, 0.0],
                0,
            );
        }
    }

    world.insert_resource(scratch);
}

fn mark_canvas_layout_dirty(state: &mut UICanvasState) {
    for node in &mut state.dom.nodes {
        node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
        node.dirty.insert(DirtyFlags::PAINT_DIRTY);
    }
    state.shaped_text.clear();
    state.shaped_text_keys.clear();
    state.shaped_text_atlas_keys.clear();
    state.geometry_cache.clear();
}

pub fn build_canvas_state_from_doc(
    doc: &crate::document::UIDocument,
    document_key: Option<&str>,
    mode: crate::canvas::RenderMode,
    scale_mode: crate::canvas::CanvasScaleMode,
    target_window: WindowId,
    sort_order: i32,
    target_camera: Option<acacia_core::Entity>,
    world_placement: Option<acacia_core::Entity>,
    reference_resolution: [f32; 2],
    screen_match_mode: crate::canvas::CanvasScreenMatchMode,
    match_width_or_height: f32,
    pixels_per_unit: f32,
    world_size: [f32; 2],
    depth_test: bool,
    face_camera: bool,
) -> UICanvasState {
    let mut dom = DomTree {
        nodes: doc.dom.nodes.clone(),
        root: doc.dom.root,
    };

    let mut layout_tree = LayoutTree::new();

    for i in 0..dom.nodes.len() {
        let style = computed_to_taffy(&dom.nodes[i].computed_style);
        let taffy_id = layout_tree.add_node(style, i as u32);
        dom.nodes[i].taffy_node = Some(taffy_id);
    }

    for i in 0..dom.nodes.len() {
        for &child_idx in &dom.nodes[i].children {
            if let (Some(parent_taffy), Some(child_taffy)) = (
                dom.nodes[i].taffy_node,
                dom.nodes[child_idx as usize].taffy_node,
            ) {
                layout_tree.add_child(parent_taffy, child_taffy);
            }
        }
    }

    for node in &mut dom.nodes {
        node.dirty = DirtyFlags::all();
    }

    // Resolve external `<link>` hrefs into catalog keys relative to the
    // document's own key. Drop them (with a warning) when the document key
    // cannot be resolved, and dedup so each href is requested only once.
    let pending_css_keys = if doc.css_hrefs.is_empty() {
        Vec::new()
    } else {
        match document_key {
            Some(base) => {
                let mut seen = HashSet::new();
                let mut keys = Vec::new();
                for href in &doc.css_hrefs {
                    let key = resolve_css_href(base, href);
                    if seen.insert(key.clone()) {
                        keys.push(key);
                    }
                }
                keys
            }
            None => {
                tracing::warn!(
                    "UI document key could not be resolved; dropping {} external stylesheet href(s)",
                    doc.css_hrefs.len()
                );
                Vec::new()
            }
        }
    };

    UICanvasState {
        dom,
        layout_tree,
        paint_list: PaintList::new(),
        shaped_text: HashMap::new(),
        shaped_text_keys: HashMap::new(),
        shaped_text_atlas_keys: HashMap::new(),
        measure_cache: HashMap::new(),
        stylesheets: doc.stylesheets.clone(),
        pending_css_keys,
        css_handles: Vec::new(),
        needs_full_rebuild: true,
        last_layout_size: None,
        render_mode: mode,
        scale_mode,
        target_window,
        sort_order,
        target_camera,
        world_placement,
        reference_resolution,
        screen_match_mode,
        match_width_or_height,
        pixels_per_unit,
        world_size,
        depth_test,
        face_camera,
        transitions: HashMap::new(),
        geometry_cache: GeometryCache::new(),
        hovered_node: None,
        pressed_node: None,
        compositor_opacity: HashMap::new(),
    }
}

pub fn replace_canvas_state_document(state: &mut UICanvasState, doc: &crate::document::UIDocument) {
    if canvas_state_document_matches(state, doc) {
        return;
    }
    *state = build_canvas_state_from_doc(
        doc,
        None,
        state.render_mode,
        state.scale_mode,
        state.target_window,
        state.sort_order,
        state.target_camera,
        state.world_placement,
        state.reference_resolution,
        state.screen_match_mode,
        state.match_width_or_height,
        state.pixels_per_unit,
        state.world_size,
        state.depth_test,
        state.face_camera,
    );
}

fn canvas_state_document_matches(state: &UICanvasState, doc: &crate::document::UIDocument) -> bool {
    dom_content_matches(&state.dom, &doc.dom)
        && state.stylesheets == doc.stylesheets
        // Runtime replacement has no document key, so external hrefs would be
        // dropped on rebuild. Resolved stylesheet content is compared above.
        && state.pending_css_keys.is_empty()
}

fn dom_content_matches(left: &DomTree, right: &DomTree) -> bool {
    left.root == right.root
        && left.nodes.len() == right.nodes.len()
        && left
            .nodes
            .iter()
            .zip(&right.nodes)
            .all(|(left, right)| dom_node_content_matches(left, right))
}

fn dom_node_content_matches(left: &DomNode, right: &DomNode) -> bool {
    left.tag == right.tag
        && left.id == right.id
        && left.classes == right.classes
        && left.attributes == right.attributes
        && left.text_content == right.text_content
        && left.parent == right.parent
        && left.children == right.children
        && left.pseudo_state == right.pseudo_state
        && left.scroll_offset == right.scroll_offset
}

/// Resolve an external stylesheet `href` against the document's own catalog
/// key. Hrefs that are already absolute (`assets://`, `project://`, or a
/// leading `/`) are used as-is; otherwise the href is joined onto the
/// directory portion of the document key.
fn resolve_css_href(document_key: &str, href: &str) -> String {
    if href.starts_with("assets://") || href.starts_with("project://") || href.starts_with('/') {
        return href.trim_start_matches('/').to_string();
    }
    // Drop any `#fragment` and keep only the directory of the document key.
    let base_path = document_key.split('#').next().unwrap_or(document_key);
    match base_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{href}"),
        None => href.to_string(),
    }
}

// ---------------------------------------------------------------------------
// External stylesheet loading: request `.css` assets referenced by `<link>`
// tags, then restyle the canvas once they arrive.
//
// Rendering is intentionally progressive: the document renders with its inline
// stylesheets first, then restyles when external sheets finish loading (no
// FOUC-blocking wait). External sheets are appended after all inline sheets so
// they take precedence in the cascade.
// ---------------------------------------------------------------------------

/// Request `ExternalStylesheet` loads for any pending css keys on each canvas.
pub fn ui_css_load_system(world: &mut World) {
    let server_ptr: *const AssetServer = match world.get_resource::<AssetServer>() {
        Some(s) => s as *const AssetServer,
        None => return,
    };

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        if state.pending_css_keys.is_empty() {
            continue;
        }
        let pending = drain_vec_preserving_capacity(&mut state.pending_css_keys);
        // SAFETY: AssetServer is a separate resource from UiDocumentStore.
        let server = unsafe { &*server_ptr };
        for key in pending {
            match server.load_key::<ExternalStylesheet>(&key) {
                Ok(handle) => state.css_handles.push(handle),
                Err(err) => {
                    tracing::warn!("failed to load external stylesheet '{key}': {err}");
                }
            }
        }
    }
}

/// Poll requested external stylesheet handles; append loaded sheets to the
/// canvas (after inline sheets) and mark the tree STYLE_DIRTY so styles
/// re-resolve. Drop handles that failed or went missing.
pub fn ui_css_restyle_system(world: &mut World) {
    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        if state.css_handles.is_empty() {
            continue;
        }

        let mut restyled = false;
        let mut i = 0;
        while i < state.css_handles.len() {
            match state.css_handles[i].state() {
                acacia_loader::HandleState::Loaded => {
                    if let Some(sheet) = state.css_handles[i].get() {
                        // Append after all inline sheets to give external
                        // sheets precedence in the cascade.
                        state.stylesheets.push(sheet.stylesheet.clone());
                    }
                    state.css_handles.swap_remove(i);
                    restyled = true;
                }
                acacia_loader::HandleState::Failed | acacia_loader::HandleState::Missing => {
                    let error = state.css_handles[i]
                        .error()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "unknown error".to_string());
                    tracing::warn!("external stylesheet failed to load: {error}");
                    state.css_handles.swap_remove(i);
                }
                _ => i += 1,
            }
        }

        if restyled {
            state
                .dom
                .mark_dirty(state.dom.root, DirtyFlags::STYLE_DIRTY);
        }
    }
}

// ---------------------------------------------------------------------------
// Style resolution: cascade CSS rules onto dirty nodes
// ---------------------------------------------------------------------------

pub fn ui_style_resolution_system(world: &mut World) {
    let time_secs = world.get_resource::<Time>().map_or(0.0, |t| t.total_secs());

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        resolve_styles_for_canvas(state, time_secs);
    }
}

fn resolve_styles_for_canvas(state: &mut UICanvasState, time_secs: f64) {
    let node_count = state.dom.nodes.len();
    for i in 0..node_count {
        let idx = i as u32;
        if !state.dom.nodes[i].dirty.intersects(DirtyFlags::STYLE_DIRTY) {
            continue;
        }

        let old_style = state.dom.nodes[i].computed_style.clone();

        let parent_style = state.dom.nodes[i]
            .parent
            .map(|pi| state.dom.nodes[pi as usize].computed_style.clone());

        let computed =
            StyleResolver::resolve(&state.dom, idx, parent_style.as_ref(), &state.stylesheets);

        // Detect transitions before overwriting the style.
        if !computed.transition.is_empty() {
            let existing = state.transitions.entry(idx).or_default();
            transition::detect_transitions(&old_style, &computed, existing, time_secs);
        }

        state.dom.nodes[i].computed_style = computed;
        state.dom.nodes[i].dirty.remove(DirtyFlags::STYLE_DIRTY);
        state.dom.nodes[i].dirty.insert(DirtyFlags::LAYOUT_DIRTY);

        let taffy_style = computed_to_taffy(&state.dom.nodes[i].computed_style);
        if let Some(taffy_id) = state.dom.nodes[i].taffy_node {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }
    }
}

// ---------------------------------------------------------------------------
// Transition tick: advance active CSS transitions each frame
// ---------------------------------------------------------------------------

pub fn ui_transition_system(world: &mut World) {
    let time_secs = world.get_resource::<Time>().map_or(0.0, |t| t.total_secs());
    let mut scratch = world
        .remove_resource::<UiTransitionScratch>()
        .unwrap_or_default();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        world.insert_resource(scratch);
        return;
    };

    for (_entity, state) in store.iter_mut() {
        scratch.empty_nodes.clear();

        for (&node_idx, transitions) in state.transitions.iter_mut() {
            let node = match state.dom.nodes.get_mut(node_idx as usize) {
                Some(n) => n,
                None => {
                    scratch.empty_nodes.push(node_idx);
                    continue;
                }
            };

            let mut any_layout = false;
            let mut any_paint = false;
            // Track whether a compositor-promoted opacity transition completed
            // this frame so we can bake the final value back into the cache.
            let mut compositor_opacity_completed = false;

            transitions.retain(|ts| {
                let elapsed = (time_secs - ts.start_time_secs) as f32;
                let raw_t = (elapsed / ts.duration_secs).clamp(0.0, 1.0);
                let eased_t = transition::apply_easing(ts.timing_function, raw_t);
                let value = transition::interpolate(&ts.start_value, &ts.end_value, eased_t);

                // Compositor layer promotion: opacity transitions update a
                // separate multiplier instead of dirtying the paint cache.
                if transition::is_compositor_promoted(&ts.property) {
                    if let transition::AnimatableValue::Float(v) = &value {
                        if raw_t < 1.0 {
                            // Mid-transition: store the interpolated opacity
                            // without marking the node dirty.
                            state.compositor_opacity.insert(node_idx, *v);
                            // Still apply to computed_style so reads reflect
                            // the current value, but do NOT mark paint dirty.
                            transition::apply_animatable(
                                &mut node.computed_style,
                                &ts.property,
                                &value,
                            );
                            return true; // keep transition alive
                        }
                        // Transition complete: apply final value and schedule
                        // a repaint so the geometry cache bakes the final
                        // opacity into the instances.
                        transition::apply_animatable(
                            &mut node.computed_style,
                            &ts.property,
                            &value,
                        );
                        compositor_opacity_completed = true;
                        return false; // remove transition
                    }
                }

                transition::apply_animatable(&mut node.computed_style, &ts.property, &value);

                if transition::is_layout_affecting(&ts.property) {
                    any_layout = true;
                }
                any_paint = true;

                // Keep the transition if not yet complete.
                raw_t < 1.0
            });

            if compositor_opacity_completed {
                state.compositor_opacity.remove(&node_idx);
                any_paint = true;
            }

            if any_paint {
                node.dirty.insert(DirtyFlags::PAINT_DIRTY);
            }
            if any_layout {
                node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
                // Also update the taffy style so layout reflects the
                // interpolated value.
                let taffy_style = computed_to_taffy(&node.computed_style);
                if let Some(taffy_id) = node.taffy_node {
                    state.layout_tree.set_style(taffy_id, taffy_style);
                }
            }

            if transitions.is_empty() {
                scratch.empty_nodes.push(node_idx);
            }
        }

        for idx in scratch.empty_nodes.drain(..) {
            state.transitions.remove(&idx);
        }
    }

    world.insert_resource(scratch);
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

fn authoring_screen_camera_target(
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

fn sanitized_normalized_viewport(viewport: [f32; 4]) -> [f32; 4] {
    let [x, y, width, height] = viewport;
    if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let x = x.clamp(0.0, 1.0);
    let y = y.clamp(0.0, 1.0);
    let width = if width > 0.0 { width } else { 1.0 }.min(1.0 - x);
    let height = if height > 0.0 { height } else { 1.0 }.min(1.0 - y);
    if width <= 0.0 || height <= 0.0 {
        [0.0, 0.0, 1.0, 1.0]
    } else {
        [x, y, width, height]
    }
}

fn screen_camera_viewports_into(
    world: &World,
    viewports: &mut HashMap<acacia_core::Entity, [f32; 4]>,
) {
    viewports.clear();
    world.query_each::<(acacia_core::Entity, &acacia_render::Camera3D), ()>(|(entity, camera)| {
        viewports.insert(
            entity,
            sanitized_normalized_viewport([
                camera.viewport.x,
                camera.viewport.y,
                camera.viewport.width,
                camera.viewport.height,
            ]),
        );
    });
    #[cfg(feature = "render2d-camera")]
    world.query_each::<(acacia_core::Entity, &acacia_render2d::Camera2D), ()>(
        |(entity, camera)| {
            viewports.insert(entity, sanitized_normalized_viewport(camera.viewport));
        },
    );
}

fn screen_camera_viewport_for_state(
    state: &UICanvasState,
    viewports: &HashMap<acacia_core::Entity, [f32; 4]>,
) -> Option<[f32; 4]> {
    if state.render_mode != crate::canvas::RenderMode::ScreenSpaceCamera {
        return None;
    }
    state
        .target_camera
        .and_then(|target| viewports.get(&target).copied())
}

fn canvas_viewport_size(
    state: &UICanvasState,
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
    camera_viewports: &HashMap<acacia_core::Entity, [f32; 4]>,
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

fn canvas_layout_size(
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

fn screen_space_rect(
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
// Paint: depth-first traversal with borders and overflow clipping
// ---------------------------------------------------------------------------

pub fn ui_paint_system(world: &mut World) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let mut overlay_list = world.remove_resource::<UiOverlayDrawList>();
    let mut camera_list = world.remove_resource::<UiScreenCameraDrawList>();
    let mut world_list = world.remove_resource::<UiWorldSpaceDrawList>();
    if let Some(list) = overlay_list.as_mut() {
        list.entries.clear();
    }
    if let Some(list) = camera_list.as_mut() {
        list.entries.clear();
    }
    if let Some(list) = world_list.as_mut() {
        list.entries.clear();
    }
    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        if let Some(list) = overlay_list {
            world.insert_resource(list);
        }
        if let Some(list) = camera_list {
            world.insert_resource(list);
        }
        if let Some(list) = world_list {
            world.insert_resource(list);
        }
        return;
    };
    let frame_context = unsafe { &*frame_context_ptr };

    let mut overlay_builder = DrawListBuilder::new();
    let mut next_view_index = 1u32;

    for (entity, state) in store.iter_mut() {
        overlay_builder.flush();
        let batch_start = overlay_builder.batch_len();

        let mut painter = UiPainter::new();
        paint_node_cached(
            &state.dom,
            &state.layout_tree,
            &state.shaped_text,
            &mut state.geometry_cache,
            &state.compositor_opacity,
            state.dom.root,
            0.0,
            0.0,
            &mut painter,
            &mut overlay_builder,
        );
        overlay_builder.flush();
        let batch_count = overlay_builder.batch_len() - batch_start;
        let layout_size = state
            .last_layout_size
            .unwrap_or_else(|| match state.render_mode {
                crate::canvas::RenderMode::WorldSpace => [
                    (state.world_size[0] * state.pixels_per_unit).max(1.0),
                    (state.world_size[1] * state.pixels_per_unit).max(1.0),
                ],
                crate::canvas::RenderMode::ScreenSpaceOverlay
                | crate::canvas::RenderMode::ScreenSpaceCamera => state.reference_resolution,
            });
        let needs_dedicated_view = state.render_mode == crate::canvas::RenderMode::WorldSpace
            || state.scale_mode == CanvasScaleMode::ScaleWithScreenSize;
        let view_index = if needs_dedicated_view {
            let index = next_view_index;
            next_view_index = next_view_index.saturating_add(1);
            index
        } else {
            0
        };

        let entry = UiCanvasDrawEntry {
            entity: *entity,
            target_window: state.target_window,
            sort_order: state.sort_order,
            target_camera: state.target_camera,
            world_placement: state.world_placement,
            view_index,
            layout_size,
            screen_rect: frame_context
                .window_sizes
                .get(&state.target_window)
                .copied()
                .and_then(|(vp_w, vp_h)| {
                    let scale_factor = frame_context
                        .window_scales
                        .get(&state.target_window)
                        .copied()
                        .unwrap_or(1.0);
                    let authoring_rect = authoring_screen_camera_target(
                        state,
                        frame_context.authoring_preview.as_ref(),
                    )
                    .map(|target| target.rect);
                    let runtime_viewport =
                        screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
                    screen_space_rect(
                        state,
                        vp_w,
                        vp_h,
                        scale_factor,
                        authoring_rect,
                        runtime_viewport,
                    )
                }),
            pixels_per_unit: state.pixels_per_unit,
            world_size: state.world_size,
            depth_test: state.depth_test,
            face_camera: state.face_camera,
            batch_start,
            batch_count,
        };
        match state.render_mode {
            crate::canvas::RenderMode::ScreenSpaceOverlay => {
                if let Some(list) = overlay_list.as_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::ScreenSpaceCamera => {
                if let Some(list) = camera_list.as_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::WorldSpace => {
                if let Some(list) = world_list.as_mut() {
                    list.entries.push(UiCanvasDrawEntry {
                        target_camera: None,
                        ..entry
                    });
                }
            }
        }

        for node in &mut state.dom.nodes {
            node.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
    }

    let draw_list = overlay_builder.finish();

    if let Some(existing) = world.get_resource_mut::<UiDrawList>() {
        *existing = draw_list;
    }

    if let Some(mut list) = overlay_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
    if let Some(mut list) = camera_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
    if let Some(mut list) = world_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
}

/// Walk the DOM tree depth-first, using the geometry cache for incremental
/// paint updates. Dirty nodes re-emit their geometry and update the cache;
/// clean nodes replay their cached instances directly.
///
/// Nodes with an active compositor-promoted opacity transition replay cached
/// geometry with the alpha channel multiplied by the compositor opacity value,
/// avoiding style resolution, layout, and tessellation.
#[allow(clippy::too_many_arguments)]
fn paint_node_cached(
    dom: &DomTree,
    layout_tree: &LayoutTree,
    shaped_text: &HashMap<u32, ShapedText>,
    cache: &mut GeometryCache,
    compositor_opacity: &HashMap<u32, f32>,
    idx: u32,
    origin_x: f32,
    origin_y: f32,
    painter: &mut UiPainter,
    builder: &mut DrawListBuilder,
) {
    let node = &dom.nodes[idx as usize];
    let style = &node.computed_style;

    if style.display == Display::None {
        return;
    }
    let taffy_id = match node.taffy_node {
        Some(id) => id,
        None => return,
    };
    let layout = layout_tree.layout(taffy_id);
    let absolute_layout = acacia_ui_layout::LayoutResult {
        x: origin_x + layout.x,
        y: origin_y + layout.y,
        width: layout.width,
        height: layout.height,
    };

    // Clip management always runs regardless of dirty state so that the
    // scissor stack remains correct for child nodes.
    let clip_pushed = style.overflow == Overflow::Hidden;
    if clip_pushed {
        painter.push_clip(
            absolute_layout.x,
            absolute_layout.y,
            absolute_layout.width,
            absolute_layout.height,
        );
        builder.set_scissor(painter.current_scissor());
    }

    if node.dirty.intersects(DirtyFlags::PAINT_DIRTY) {
        // Node is dirty: re-emit geometry and store in cache.
        if let Some(&opacity) = compositor_opacity.get(&idx) {
            // Compositor layer promotion: emit geometry at opacity=1.0 so the
            // cache stores opacity-neutral instances. Then replay with the
            // current interpolated opacity applied.
            let geo = emit_node_geometry_with_opacity(
                style,
                &absolute_layout,
                shaped_text.get(&idx),
                1.0,
            );
            replay_geometry_with_opacity(&geo, builder, opacity);
            cache.insert(idx, geo);
        } else {
            let geo = emit_node_geometry(style, &absolute_layout, shaped_text.get(&idx));
            replay_geometry(&geo, builder);
            cache.insert(idx, geo);
        }
    } else if let Some(&opacity) = compositor_opacity.get(&idx) {
        // Compositor layer promotion: the node's geometry is clean but it has
        // an active opacity transition. Replay the cached geometry with the
        // interpolated opacity multiplied into the alpha channels.
        if let Some(geo) = cache.get(idx) {
            replay_geometry_with_opacity(geo, builder, opacity);
        }
    } else if let Some(geo) = cache.get(idx) {
        // Node is clean: replay cached instances.
        replay_geometry(geo, builder);
    }

    // Recurse into children.
    for &child_idx in &node.children {
        paint_node_cached(
            dom,
            layout_tree,
            shaped_text,
            cache,
            compositor_opacity,
            child_idx,
            absolute_layout.x,
            absolute_layout.y,
            painter,
            builder,
        );
    }

    if clip_pushed {
        painter.pop_clip();
        builder.set_scissor(painter.current_scissor());
    }
}

/// Emit geometry for a single DOM node (not its children) and return it as a
/// [`NodeGeometry`] suitable for caching.
fn emit_node_geometry(
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    shaped: Option<&ShapedText>,
) -> NodeGeometry {
    emit_node_geometry_with_opacity(style, layout, shaped, style.opacity)
}

/// Emit geometry for a single DOM node with an explicit opacity override.
///
/// Used by compositor layer promotion to emit geometry at opacity=1.0 so the
/// cache stores opacity-neutral instances that can be cheaply adjusted each
/// frame.
fn emit_node_geometry_with_opacity(
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    shaped: Option<&ShapedText>,
    opacity: f32,
) -> NodeGeometry {
    let mut geo = NodeGeometry::default();
    let corner_radius = resolve_lp(&style.border_radius.top_left, layout.width);

    // Outset box shadows (rendered behind the element)
    for shadow in &style.box_shadow {
        if shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let expand = shadow.spread_radius + shadow.blur_radius;
        let sx = layout.x + shadow.offset_x - expand;
        let sy = layout.y + shadow.offset_y - expand;
        let sw = layout.width + 2.0 * expand;
        let sh = layout.height + 2.0 * expand;
        geo.shadows.push(UiShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: [sc.r, sc.g, sc.b, sc.a * opacity],
            corner_radius,
            blur_radius: shadow.blur_radius,
            inset: 0.0,
            _padding: 0.0,
        });
    }

    // Background
    let bg = style.background_color;
    if bg.a > 0.0 && layout.width > 0.0 && layout.height > 0.0 {
        geo.rects.push(UiRectInstance {
            position: [layout.x, layout.y],
            size: [layout.width, layout.height],
            color: [bg.r, bg.g, bg.b, bg.a * opacity],
            corner_radius,
            _padding: [0.0; 3],
        });
    }

    // Background image
    if !style.background_image.is_empty() && layout.width > 0.0 && layout.height > 0.0 {
        geo.images.push(UiImageInstance {
            key: style.background_image.clone(),
            instance: UiTextInstance {
                position: [layout.x, layout.y],
                size: [layout.width, layout.height],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, opacity],
            },
        });
    }

    // Borders
    emit_borders_to_geo(
        style,
        layout.x,
        layout.y,
        layout.width,
        layout.height,
        opacity,
        &mut geo.rects,
    );

    // Inset box shadows (rendered inside the element, after background/borders)
    for shadow in &style.box_shadow {
        if !shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let sx = layout.x + shadow.offset_x;
        let sy = layout.y + shadow.offset_y;
        let sw = layout.width;
        let sh = layout.height;
        geo.shadows.push(UiShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: [sc.r, sc.g, sc.b, sc.a * opacity],
            corner_radius,
            blur_radius: shadow.blur_radius,
            inset: 1.0,
            _padding: 0.0,
        });
    }

    // Text
    if let Some(shaped) = shaped {
        let c = style.color;
        for line in &shaped.lines {
            let text_offset_x =
                line_text_offset_x(style.text_align, layout.width, shaped_line_width(line));
            for glyph in &line.glyphs {
                if glyph.width > 0.0 && glyph.height > 0.0 {
                    geo.text.push(UiTextInstance {
                        position: [layout.x + text_offset_x + glyph.x, layout.y + glyph.y],
                        size: [glyph.width, glyph.height],
                        uv_min: glyph.uv_min,
                        uv_max: glyph.uv_max,
                        color: [c.r, c.g, c.b, c.a * opacity],
                    });
                }
            }
        }
    }

    geo
}

fn shaped_line_width(line: &acacia_ui_text::ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.x + glyph.width)
        .fold(0.0f32, f32::max)
}

fn line_text_offset_x(text_align: TextAlign, layout_width: f32, line_width: f32) -> f32 {
    let remaining = (layout_width - line_width).max(0.0);
    match text_align {
        TextAlign::Center => remaining * 0.5,
        TextAlign::Right => remaining,
        TextAlign::Left | TextAlign::Justify => 0.0,
    }
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder.
fn replay_geometry(geo: &NodeGeometry, builder: &mut DrawListBuilder) {
    replay_geometry_with_opacity(geo, builder, 1.0);
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder,
/// multiplying every instance's alpha channel by `opacity`. When `opacity`
/// is 1.0 the multiplication is skipped, avoiding needless copies.
fn replay_geometry_with_opacity(geo: &NodeGeometry, builder: &mut DrawListBuilder, opacity: f32) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    for s in &geo.shadows {
        let mut s = *s;
        if apply {
            s.color[3] *= opacity;
        }
        builder.push_shadow(s);
    }
    for r in &geo.rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
    for i in &geo.images {
        let mut i = i.clone();
        if apply {
            i.instance.color[3] *= opacity;
        }
        builder.push_image(i);
    }
    for t in &geo.text {
        let mut t = *t;
        if apply {
            t.color[3] *= opacity;
        }
        builder.push_text(t);
    }
}

/// Emit border rects into a vec (for geometry cache collection).
#[allow(clippy::too_many_arguments)]
fn emit_borders_to_geo(
    style: &ComputedStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    rects: &mut Vec<UiRectInstance>,
) {
    let bc = style.border_color;
    if bc.a <= 0.0 {
        return;
    }
    let color = [bc.r, bc.g, bc.b, bc.a * opacity];

    let top = resolve_lp(&style.border_width.top, h);
    let right = resolve_lp(&style.border_width.right, w);
    let bottom = resolve_lp(&style.border_width.bottom, h);
    let left = resolve_lp(&style.border_width.left, w);

    if top > 0.0 {
        rects.push(UiRectInstance {
            position: [x, y],
            size: [w, top],
            color,
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
    }
    if bottom > 0.0 {
        rects.push(UiRectInstance {
            position: [x, y + h - bottom],
            size: [w, bottom],
            color,
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
    }
    if left > 0.0 {
        rects.push(UiRectInstance {
            position: [x, y + top],
            size: [left, h - top - bottom],
            color,
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
    }
    if right > 0.0 {
        rects.push(UiRectInstance {
            position: [x + w - right, y + top],
            size: [right, h - top - bottom],
            color,
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
    }
}

fn resolve_lp(lp: &LengthPercentage, reference: f32) -> f32 {
    match lp {
        LengthPercentage::Px(px) => *px,
        LengthPercentage::Percent(pct) => reference * pct / 100.0,
    }
}

// ---------------------------------------------------------------------------
// Draw list builder: batches rects/text with per-region scissors
// ---------------------------------------------------------------------------

struct DrawListBuilder {
    draw_list: UiDrawList,
    current_scissor: Option<[u32; 4]>,
    shadow_batch_start: u32,
    rect_batch_start: u32,
    text_batch_start: u32,
    image_batch_start: u32,
    current_image_key: Option<String>,
}

impl DrawListBuilder {
    fn new() -> Self {
        Self {
            draw_list: UiDrawList::new(),
            current_scissor: None,
            shadow_batch_start: 0,
            rect_batch_start: 0,
            text_batch_start: 0,
            image_batch_start: 0,
            current_image_key: None,
        }
    }

    fn set_scissor(&mut self, scissor: Option<[u32; 4]>) {
        if scissor != self.current_scissor {
            self.flush();
            self.current_scissor = scissor;
        }
    }

    fn batch_len(&self) -> usize {
        self.draw_list.batches.len()
    }

    fn push_shadow(&mut self, shadow: UiShadowInstance) {
        self.draw_list.shadow_instances.push(shadow);
    }

    fn push_rect(&mut self, rect: UiRectInstance) {
        self.draw_list.rect_instances.push(rect);
    }

    fn push_text(&mut self, text: UiTextInstance) {
        self.draw_list.text_instances.push(text);
    }

    fn push_image(&mut self, image: UiImageInstance) {
        // Each image batch binds a single texture, so a key change flushes the
        // pending batches (mirroring the scissor-change flush). This also
        // splits distinct `<Video>` surfaces, which carry `video:<n>` keys.
        let pending_image_count =
            self.draw_list.image_instances.len() as u32 - self.image_batch_start;
        if pending_image_count == 0 {
            self.current_image_key = Some(image.key.clone());
        } else if self.current_image_key.as_deref() != Some(image.key.as_str()) {
            self.flush();
            self.current_image_key = Some(image.key.clone());
        }
        self.draw_list.image_instances.push(image.instance);
    }

    fn flush(&mut self) {
        // Shadows first so outset shadows render behind elements
        let shadow_end = self.draw_list.shadow_instances.len() as u32;
        let shadow_count = shadow_end - self.shadow_batch_start;
        if shadow_count > 0 {
            self.draw_list.batches.push(UiBatch {
                kind: BatchKind::Shadow,
                instance_start: self.shadow_batch_start,
                instance_count: shadow_count,
                scissor: self.current_scissor,
                image_key: None,
            });
            self.shadow_batch_start = shadow_end;
        }

        let rect_end = self.draw_list.rect_instances.len() as u32;
        let rect_count = rect_end - self.rect_batch_start;
        if rect_count > 0 {
            self.draw_list.batches.push(UiBatch {
                kind: BatchKind::Rect,
                instance_start: self.rect_batch_start,
                instance_count: rect_count,
                scissor: self.current_scissor,
                image_key: None,
            });
            self.rect_batch_start = rect_end;
        }

        let text_end = self.draw_list.text_instances.len() as u32;
        let text_count = text_end - self.text_batch_start;
        if text_count > 0 {
            self.draw_list.batches.push(UiBatch {
                kind: BatchKind::Text,
                instance_start: self.text_batch_start,
                instance_count: text_count,
                scissor: self.current_scissor,
                image_key: None,
            });
            self.text_batch_start = text_end;
        }

        let image_end = self.draw_list.image_instances.len() as u32;
        let image_count = image_end - self.image_batch_start;
        if image_count > 0 {
            self.draw_list.batches.push(UiBatch {
                kind: BatchKind::Image,
                instance_start: self.image_batch_start,
                instance_count: image_count,
                scissor: self.current_scissor,
                image_key: self.current_image_key.clone(),
            });
            self.image_batch_start = image_end;
            self.current_image_key = None;
        }
    }

    fn finish(mut self) -> UiDrawList {
        self.flush();
        self.draw_list
    }
}

// ---------------------------------------------------------------------------
// GPU upload: push draw list + glyph atlas to GPU
// ---------------------------------------------------------------------------

fn ui_pipeline_target_format(
    world: &World,
    settings: &acacia_render::RenderTargetSettings,
) -> Option<wgpu::TextureFormat> {
    let Some(pipeline) = world.get_resource::<acacia_render::RenderPipeline>() else {
        return Some(settings.ldr_format);
    };
    let Some(feature) = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::ui_overlay")
    else {
        return Some(settings.ldr_format);
    };
    let Some(target) = feature.produces.iter().find_map(|slot| match slot {
        acacia_render::PipelineSlot::Color(name) => Some(name.as_str()),
        acacia_render::PipelineSlot::Depth(_) | acacia_render::PipelineSlot::Buffer(_) => None,
    }) else {
        return Some(settings.ldr_format);
    };

    match target {
        "ldr" => Some(settings.ldr_format),
        "hdr" => Some(settings.hdr_format),
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT => world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|target| target.format),
        _ => None,
    }
}

pub fn ui_gpu_upload_system(world: &mut World) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let target_settings = world
        .get_resource::<acacia_render::RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let Some(target_format) = ui_pipeline_target_format(world, &target_settings) else {
        return;
    };
    let depth_format = target_settings.depth_format;
    let needs_pipeline = world
        .get_resource::<UiPipelineRes>()
        .map_or(true, |pipeline| {
            pipeline.target_format != target_format || pipeline.depth_format != depth_format
        });

    if needs_pipeline {
        if let Some(gpu) = world.get_resource::<acacia_gpu::GpuDevice>() {
            let pipeline_res = UiPipelineRes::new(gpu, target_format, depth_format);
            world.insert_resource(pipeline_res);
        }
    }

    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
        return;
    };
    if draw_list.batches.is_empty() {
        return;
    }
    let draw_list_ptr: *const UiDrawList = draw_list;

    let Some(gpu) = world.get_resource::<acacia_gpu::GpuDevice>() else {
        return;
    };
    let gpu_ptr: *const acacia_gpu::GpuDevice = gpu;

    let asset_server_ptr = world
        .get_resource::<AssetServer>()
        .map(|server| server as *const AssetServer)
        .unwrap_or(std::ptr::null());

    let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
        return;
    };
    let pipeline_ptr: *const UiPipelineRes = pipeline_res;

    let Some(atlas) = world.get_resource_mut::<GlyphAtlas>() else {
        return;
    };
    let atlas_ptr: *mut GlyphAtlas = atlas;

    let frame_context = unsafe { &*frame_context_ptr };
    let (vp_w, vp_h) = frame_context
        .window_sizes
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or((1920.0, 1080.0));
    let view_matrix_count = ui_view_matrix_count(world);

    let mut upload_scratch = world
        .remove_resource::<UiGpuUploadScratch>()
        .unwrap_or_default();
    unsafe {
        ui_image_keys_into(
            &*draw_list_ptr,
            &mut upload_scratch.image_keys,
            &mut upload_scratch.image_key_seen,
        );
    }
    ui_screen_view_matrices_into(world, &mut upload_scratch.screen_view_matrices);

    let Some(gpu_buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(upload_scratch);
        return;
    };

    // SAFETY: All pointed-to resources occupy separate slots in the resource map.
    // We only write through gpu_buffers and atlas (clear_dirty), which are disjoint.
    unsafe {
        let draw_list = &*draw_list_ptr;
        let gpu = &*gpu_ptr;
        let pipeline_res = &*pipeline_ptr;
        let atlas = &mut *atlas_ptr;

        let device = gpu.device();
        let queue = gpu.queue();

        gpu_buffers.ensure_buffers(
            device,
            view_matrix_count,
            draw_list.rect_instances.len(),
            draw_list.text_instances.len(),
            draw_list.shadow_instances.len(),
            draw_list.image_instances.len(),
            pipeline_res,
        );
        gpu_buffers.ensure_atlas(device, atlas.width(), atlas.height(), pipeline_res);
        resolve_referenced_ui_images_into(
            gpu_buffers,
            if asset_server_ptr.is_null() {
                None
            } else {
                Some(&*asset_server_ptr)
            },
            device,
            queue,
            pipeline_res,
            &upload_scratch.image_keys,
            &mut upload_scratch.resolved_image_uvs,
        );
        let image_instances = if upload_scratch.resolved_image_uvs.is_empty() {
            &draw_list.image_instances
        } else {
            resolved_ui_image_instances_into(
                draw_list,
                &upload_scratch.resolved_image_uvs,
                &mut upload_scratch.resolved_image_instances,
            );
            &upload_scratch.resolved_image_instances
        };
        gpu_buffers.upload_view_matrix(queue, vp_w, vp_h);
        for (view_index, [width, height]) in &upload_scratch.screen_view_matrices {
            gpu_buffers.upload_orthographic_view_matrix_at(queue, *view_index, *width, *height);
        }
        gpu_buffers.upload_shadow_instances(queue, &draw_list.shadow_instances);
        gpu_buffers.upload_rect_instances(queue, &draw_list.rect_instances);
        gpu_buffers.upload_text_instances(queue, &draw_list.text_instances);
        gpu_buffers.upload_image_instances(queue, image_instances);

        if atlas.is_dirty() {
            gpu_buffers.upload_atlas(queue, atlas.data(), atlas.width(), atlas.height());
            atlas.clear_dirty();
        }
    }
    world.insert_resource(upload_scratch);
}

/// Like [`ui_gpu_upload_system`] but accepts an external GPU device reference
/// instead of reading it from the world. Use this when the `GpuDevice` is not
/// stored as a world resource (e.g. in the editor where it lives on the engine
/// struct behind an `Arc`).
pub fn ui_gpu_upload_with_device(world: &mut World, gpu: &acacia_gpu::GpuDevice) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let target_settings = world
        .get_resource::<acacia_render::RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let Some(target_format) = ui_pipeline_target_format(world, &target_settings) else {
        return;
    };
    let depth_format = target_settings.depth_format;
    let needs_pipeline = world
        .get_resource::<UiPipelineRes>()
        .map_or(true, |pipeline| {
            pipeline.target_format != target_format || pipeline.depth_format != depth_format
        });

    if needs_pipeline {
        let pipeline_res = UiPipelineRes::new(gpu, target_format, depth_format);
        world.insert_resource(pipeline_res);
    }

    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
        return;
    };
    if draw_list.batches.is_empty() {
        return;
    }
    let draw_list_ptr: *const UiDrawList = draw_list;

    let asset_server_ptr = world
        .get_resource::<AssetServer>()
        .map(|server| server as *const AssetServer)
        .unwrap_or(std::ptr::null());

    let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
        return;
    };
    let pipeline_ptr: *const UiPipelineRes = pipeline_res;

    let Some(atlas) = world.get_resource_mut::<GlyphAtlas>() else {
        return;
    };
    let atlas_ptr: *mut GlyphAtlas = atlas;

    let frame_context = unsafe { &*frame_context_ptr };
    let (vp_w, vp_h) = frame_context
        .window_sizes
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or((1920.0, 1080.0));
    let view_matrix_count = ui_view_matrix_count(world);

    let mut upload_scratch = world
        .remove_resource::<UiGpuUploadScratch>()
        .unwrap_or_default();
    unsafe {
        ui_image_keys_into(
            &*draw_list_ptr,
            &mut upload_scratch.image_keys,
            &mut upload_scratch.image_key_seen,
        );
    }
    ui_screen_view_matrices_into(world, &mut upload_scratch.screen_view_matrices);

    let Some(gpu_buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(upload_scratch);
        return;
    };

    // SAFETY: All pointed-to resources occupy separate slots in the resource map.
    unsafe {
        let draw_list = &*draw_list_ptr;
        let pipeline_res = &*pipeline_ptr;
        let atlas = &mut *atlas_ptr;

        let device = gpu.device();
        let queue = gpu.queue();

        gpu_buffers.ensure_buffers(
            device,
            view_matrix_count,
            draw_list.rect_instances.len(),
            draw_list.text_instances.len(),
            draw_list.shadow_instances.len(),
            draw_list.image_instances.len(),
            pipeline_res,
        );
        gpu_buffers.ensure_atlas(device, atlas.width(), atlas.height(), pipeline_res);
        resolve_referenced_ui_images_into(
            gpu_buffers,
            if asset_server_ptr.is_null() {
                None
            } else {
                Some(&*asset_server_ptr)
            },
            device,
            queue,
            pipeline_res,
            &upload_scratch.image_keys,
            &mut upload_scratch.resolved_image_uvs,
        );
        let image_instances = if upload_scratch.resolved_image_uvs.is_empty() {
            &draw_list.image_instances
        } else {
            resolved_ui_image_instances_into(
                draw_list,
                &upload_scratch.resolved_image_uvs,
                &mut upload_scratch.resolved_image_instances,
            );
            &upload_scratch.resolved_image_instances
        };
        gpu_buffers.upload_view_matrix(queue, vp_w, vp_h);
        for (view_index, [width, height]) in &upload_scratch.screen_view_matrices {
            gpu_buffers.upload_orthographic_view_matrix_at(queue, *view_index, *width, *height);
        }
        gpu_buffers.upload_shadow_instances(queue, &draw_list.shadow_instances);
        gpu_buffers.upload_rect_instances(queue, &draw_list.rect_instances);
        gpu_buffers.upload_text_instances(queue, &draw_list.text_instances);
        gpu_buffers.upload_image_instances(queue, image_instances);

        if atlas.is_dirty() {
            gpu_buffers.upload_atlas(queue, atlas.data(), atlas.width(), atlas.height());
            atlas.clear_dirty();
        }
    }
    world.insert_resource(upload_scratch);
}

fn ui_image_keys_into(draw_list: &UiDrawList, keys: &mut Vec<String>, seen: &mut HashSet<String>) {
    keys.clear();
    seen.clear();
    for batch in &draw_list.batches {
        if batch.kind != BatchKind::Image || batch.instance_count == 0 {
            continue;
        }
        let Some(key) = batch.image_key.as_deref() else {
            continue;
        };
        if seen.insert(key.to_string()) {
            keys.push(key.to_string());
        }
    }
    seen.clear();
}

fn ui_view_matrix_count(world: &World) -> usize {
    let mut max_index = 0u32;
    if let Some(list) = world.get_resource::<UiOverlayDrawList>() {
        max_index = max_index.max(max_view_index(&list.entries));
    }
    if let Some(list) = world.get_resource::<UiScreenCameraDrawList>() {
        max_index = max_index.max(max_view_index(&list.entries));
    }
    if let Some(list) = world.get_resource::<UiWorldSpaceDrawList>() {
        max_index = max_index.max(max_view_index(&list.entries));
    }
    max_index as usize + 1
}

fn max_view_index(entries: &[UiCanvasDrawEntry]) -> u32 {
    entries
        .iter()
        .map(|entry| entry.view_index)
        .max()
        .unwrap_or(0)
}

fn ui_screen_view_matrices_into(world: &World, matrices: &mut Vec<(usize, [f32; 2])>) {
    matrices.clear();
    if let Some(list) = world.get_resource::<UiOverlayDrawList>() {
        push_screen_view_matrices(matrices, &list.entries);
    }
    if let Some(list) = world.get_resource::<UiScreenCameraDrawList>() {
        push_screen_view_matrices(matrices, &list.entries);
    }
}

fn push_screen_view_matrices(matrices: &mut Vec<(usize, [f32; 2])>, entries: &[UiCanvasDrawEntry]) {
    for entry in entries {
        if entry.view_index == 0 {
            continue;
        }
        matrices.push((entry.view_index as usize, entry.layout_size));
    }
}

fn resolve_referenced_ui_images_into(
    gpu_buffers: &mut UiGpuBuffers,
    asset_server: Option<&AssetServer>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline_res: &UiPipelineRes,
    image_keys: &[String],
    sprite_uvs: &mut HashMap<String, ResolvedUiImage>,
) {
    sprite_uvs.clear();
    let Some(asset_server) = asset_server else {
        return;
    };

    for key in image_keys {
        #[cfg(feature = "render2d-assets")]
        if let Some(resolved) =
            resolve_sprite_ui_image(gpu_buffers, asset_server, device, queue, pipeline_res, key)
        {
            sprite_uvs.insert(key.clone(), resolved);
            continue;
        }
        if gpu_buffers.image_bind_group(key).is_some() {
            continue;
        }
        let Ok(handle) = asset_server.load_key::<Image>(key) else {
            continue;
        };
        let Some(image) = handle.get() else {
            continue;
        };
        gpu_buffers.ensure_image_texture(device, queue, pipeline_res, key, &image);
    }
}

#[cfg(feature = "render2d-assets")]
fn resolve_sprite_ui_image(
    gpu_buffers: &mut UiGpuBuffers,
    asset_server: &AssetServer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline_res: &UiPipelineRes,
    key: &str,
) -> Option<ResolvedUiImage> {
    let handle = asset_server.load_key::<Sprite>(key).ok()?;
    let sprite = handle.get()?;
    let atlas_handle = &sprite.atlas;
    let atlas = atlas_handle.get()?;
    let texture = atlas.texture.as_ref()?;
    let image = texture.get()?;
    if gpu_buffers.image_bind_group(key).is_none() {
        gpu_buffers.ensure_image_texture(device, queue, pipeline_res, key, &image);
    }
    if gpu_buffers.image_bind_group(key).is_none() {
        return None;
    }
    Some(sprite_ui_image_uv(&sprite, &atlas))
}

#[cfg(feature = "render2d-assets")]
fn sprite_ui_image_uv(sprite: &Sprite, atlas: &TextureAtlas) -> ResolvedUiImage {
    let atlas_width = atlas.width.max(1) as f32;
    let atlas_height = atlas.height.max(1) as f32;
    ResolvedUiImage {
        uv_min: [
            sprite.rect.min.x / atlas_width,
            sprite.rect.min.y / atlas_height,
        ],
        uv_max: [
            sprite.rect.max.x / atlas_width,
            sprite.rect.max.y / atlas_height,
        ],
    }
}

fn resolved_ui_image_instances_into(
    draw_list: &UiDrawList,
    sprite_uvs: &HashMap<String, ResolvedUiImage>,
    output: &mut Vec<UiTextInstance>,
) {
    output.clear();
    output.extend_from_slice(&draw_list.image_instances);
    resolve_ui_image_instances_in_place(draw_list, sprite_uvs, output);
}

fn resolve_ui_image_instances_in_place(
    draw_list: &UiDrawList,
    sprite_uvs: &HashMap<String, ResolvedUiImage>,
    instances: &mut [UiTextInstance],
) {
    for batch in &draw_list.batches {
        if batch.kind != BatchKind::Image || batch.instance_count == 0 {
            continue;
        }
        let Some(key) = batch.image_key.as_deref() else {
            continue;
        };
        let Some(resolved) = sprite_uvs.get(key) else {
            continue;
        };
        let start = batch.instance_start as usize;
        let end = start
            .saturating_add(batch.instance_count as usize)
            .min(instances.len());
        for instance in &mut instances[start..end] {
            instance.uv_min = resolved.uv_min;
            instance.uv_max = resolved.uv_max;
        }
    }
}

// ---------------------------------------------------------------------------
// Input: hit-test mouse against layout rects, update pseudo-state
// ---------------------------------------------------------------------------

fn push_ui_event(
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

#[allow(clippy::too_many_arguments)]
fn hit_test_node(
    dom: &DomTree,
    layout_tree: &LayoutTree,
    idx: u32,
    origin_x: f32,
    origin_y: f32,
    mx: f32,
    my: f32,
    hovered_node: &mut Option<u32>,
) {
    let node = &dom.nodes[idx as usize];
    if node.computed_style.display == Display::None {
        return;
    }

    let (node_x, node_y) = if let Some(taffy_id) = node.taffy_node {
        let layout = layout_tree.layout(taffy_id);
        let x = origin_x + layout.x;
        let y = origin_y + layout.y;
        if node.computed_style.pointer_events != acacia_ui_style::PointerEvents::None
            && mx >= x
            && mx <= x + layout.width
            && my >= y
            && my <= y + layout.height
        {
            *hovered_node = Some(idx);
        }
        (x, y)
    } else {
        (origin_x, origin_y)
    };

    for &child_idx in &node.children {
        hit_test_node(
            dom,
            layout_tree,
            child_idx,
            node_x,
            node_y,
            mx,
            my,
            hovered_node,
        );
    }
}

pub fn hit_test_canvas_at(state: &UICanvasState, canvas_position: [f32; 2]) -> Option<u32> {
    let mut hovered_node = None;
    hit_test_node(
        &state.dom,
        &state.layout_tree,
        state.dom.root,
        0.0,
        0.0,
        canvas_position[0],
        canvas_position[1],
        &mut hovered_node,
    );
    hovered_node
}

pub fn canvas_position_from_window(
    world: &World,
    state: &UICanvasState,
    window_position: [f32; 2],
) -> Option<[f32; 2]> {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let frame_context = unsafe { &*frame_context_ptr };
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return world_space_canvas_position(
            world,
            state,
            window_position,
            &frame_context.window_sizes,
        );
    }
    let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
    canvas_pointer_position(
        state,
        window_position,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        runtime_viewport,
    )
}

fn local_from_canvas_pixels_state(state: &UICanvasState) -> Mat4 {
    let pixels_per_unit = state.pixels_per_unit.max(0.0001);
    let world_width = state.world_size[0].max(0.0001);
    let world_height = state.world_size[1].max(0.0001);
    Mat4::from_cols_array(&[
        1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        -1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        -world_width * 0.5,
        world_height * 0.5,
        0.0,
        1.0,
    ])
}

fn world_canvas_transform_for_hit(
    world: &World,
    state: &UICanvasState,
    view: &acacia_render::CurrentRenderView,
) -> Option<Mat4> {
    let placement = state.world_placement?;
    match view.space {
        acacia_render::RenderViewSpace::World3D => {
            let transform = world.get_component::<acacia_ecs::GlobalTransform3D>(placement)?;
            let rotation = if state.face_camera {
                view.camera_rotation
            } else {
                transform.rotation
            };
            Some(Mat4::from_scale_rotation_translation(
                transform.scale,
                rotation,
                transform.position,
            ))
        }
        acacia_render::RenderViewSpace::World2D => {
            let transform =
                world.get_component::<acacia_ecs::transform2d::GlobalTransform2D>(placement)?;
            let rotation = if state.face_camera {
                Quat::IDENTITY
            } else {
                Quat::from_rotation_z(transform.rotation)
            };
            Some(Mat4::from_scale_rotation_translation(
                Vec3::new(transform.scale.x, transform.scale.y, 1.0),
                rotation,
                Vec3::new(transform.position.x, transform.position.y, 0.0),
            ))
        }
    }
}

fn world_space_canvas_position(
    world: &World,
    state: &UICanvasState,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
) -> Option<[f32; 2]> {
    let view = world.get_resource::<acacia_render::CurrentRenderView>()?;
    let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }

    let ndc_x = window_position[0] / viewport_width * 2.0 - 1.0;
    let ndc_y = 1.0 - window_position[1] / viewport_height * 2.0;
    let canvas_world = world_canvas_transform_for_hit(world, state, view)?;
    let canvas_to_world = canvas_world * local_from_canvas_pixels_state(state);
    let world_to_canvas = canvas_to_world.inverse();

    let world_point = match view.space {
        acacia_render::RenderViewSpace::World2D => {
            let inv = view.view_projection.inverse();
            let p = inv * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
            Vec3::new(p.x / p.w, p.y / p.w, 0.0)
        }
        acacia_render::RenderViewSpace::World3D => {
            let inv = view.view_projection.inverse();
            let near = inv * Vec4::new(ndc_x, ndc_y, -1.0, 1.0);
            let far = inv * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
            let near = Vec3::new(near.x / near.w, near.y / near.w, near.z / near.w);
            let far = Vec3::new(far.x / far.w, far.y / far.w, far.z / far.w);
            let direction = far - near;
            let plane_origin = canvas_world.transform_point3(Vec3::ZERO);
            let plane_normal = canvas_world.transform_vector3(Vec3::Z).normalize_or_zero();
            let denom = plane_normal.dot(direction);
            if denom.abs() <= 1.0e-5 {
                return None;
            }
            let t = (plane_origin - near).dot(plane_normal) / denom;
            if t < 0.0 {
                return None;
            }
            near + direction * t
        }
    };

    let canvas_point = world_to_canvas.transform_point3(world_point);
    Some([canvas_point.x, canvas_point.y])
}

pub fn hit_test_canvas_from_window(
    world: &World,
    state: &UICanvasState,
    window_position: [f32; 2],
) -> Option<u32> {
    canvas_position_from_window(world, state, window_position)
        .and_then(|canvas_position| hit_test_canvas_at(state, canvas_position))
}

fn canvas_pointer_position(
    state: &UICanvasState,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[f32; 2]> {
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return None;
    }

    let target = authoring_screen_camera_target(state, preview);
    let (viewport_width, viewport_height, viewport_x, viewport_y) = if let Some(target) = target {
        let [rect_x, rect_y, rect_width, rect_height] = target.rect;
        if rect_width == 0 || rect_height == 0 {
            return None;
        }

        let rect_x = rect_x as f32;
        let rect_y = rect_y as f32;
        let rect_width = rect_width as f32;
        let rect_height = rect_height as f32;
        let [window_x, window_y] = window_position;
        if window_x < rect_x
            || window_x > rect_x + rect_width
            || window_y < rect_y
            || window_y > rect_y + rect_height
        {
            return None;
        }

        let (target_width, target_height) = target.logical_target_size();
        (
            target_width,
            target_height,
            (window_x - rect_x) * target_width / rect_width,
            (window_y - rect_y) * target_height / rect_height,
        )
    } else if state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera {
        let [x, y, width, height] = runtime_viewport?;
        let (window_width, window_height) = sizes.get(&state.target_window).copied()?;
        let rect_x = x * window_width;
        let rect_y = y * window_height;
        let rect_width = width * window_width;
        let rect_height = height * window_height;
        let [window_x, window_y] = window_position;
        if window_x < rect_x
            || window_x > rect_x + rect_width
            || window_y < rect_y
            || window_y > rect_y + rect_height
        {
            return None;
        }
        (
            rect_width,
            rect_height,
            window_x - rect_x,
            window_y - rect_y,
        )
    } else {
        let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
        (
            viewport_width,
            viewport_height,
            window_position[0],
            window_position[1],
        )
    };

    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }

    let (layout_width, layout_height) = canvas_layout_size(state, viewport_width, viewport_height);
    Some([
        viewport_x * layout_width / viewport_width,
        viewport_y * layout_height / viewport_height,
    ])
}

pub fn ui_input_system(world: &mut World) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let frame_context = unsafe { &*frame_context_ptr };
    let scale = frame_context
        .window_scales
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or(1.0);
    let (window_mx, window_my, any_held, pointer_down, pointer_up, scroll_delta) = {
        let Some(input) = world.get_resource::<acacia_input::InputResource>() else {
            return;
        };
        let [raw_mx, raw_my] = input.raw_state.mouse.position;
        let mx = raw_mx / scale;
        let my = raw_my / scale;
        let held = !input.raw_state.mouse.held.is_empty();
        let pointer_down = input
            .raw_state
            .mouse
            .down_this_frame
            .iter()
            .next()
            .map(|id| id.0.min(u8::MAX as u32) as u8);
        let pointer_up = input
            .raw_state
            .mouse
            .up_this_frame
            .iter()
            .next()
            .map(|id| id.0.min(u8::MAX as u32) as u8);
        let scroll = input.raw_state.mouse.scroll_delta;
        (mx, my, held, pointer_down, pointer_up, scroll)
    };

    let world_space_pointer_positions = {
        let mut positions = HashMap::new();
        if let Some(store) = world.get_resource::<UiDocumentStore>() {
            for (&entity, state) in store.iter() {
                if state.render_mode == crate::canvas::RenderMode::WorldSpace {
                    positions.insert(
                        entity,
                        world_space_canvas_position(
                            world,
                            state,
                            [window_mx, window_my],
                            &frame_context.window_sizes,
                        ),
                    );
                }
            }
        }
        positions
    };

    let event_queue_ptr = world
        .get_resource_mut::<UiEventQueue>()
        .map(|queue| queue as *mut UiEventQueue)
        .unwrap_or(std::ptr::null_mut());

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    for (&entity, state) in store.iter_mut() {
        if state.target_window != PRIMARY_WINDOW_ID {
            continue;
        }
        let canvas_position = if state.render_mode == crate::canvas::RenderMode::WorldSpace {
            world_space_pointer_positions
                .get(&entity)
                .copied()
                .flatten()
        } else {
            canvas_pointer_position(
                state,
                [window_mx, window_my],
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                screen_camera_viewport_for_state(state, &frame_context.camera_viewports),
            )
        };
        let event_position = canvas_position.unwrap_or([window_mx, window_my]);

        // Hit-test: depth-first order means later (deeper) nodes overwrite earlier ones
        let hovered_node = canvas_position.and_then(|position| hit_test_canvas_at(state, position));

        if state.hovered_node != hovered_node {
            if let Some(previous) = state.hovered_node {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerExit,
                    entity,
                    previous,
                    event_position,
                    [0.0, 0.0],
                    0,
                );
            }
            if let Some(current) = hovered_node {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerEnter,
                    entity,
                    current,
                    event_position,
                    [0.0, 0.0],
                    0,
                );
            }
            state.hovered_node = hovered_node;
        }

        if let (Some(button), Some(target)) = (pointer_down, hovered_node) {
            state.pressed_node = Some(target);
            push_ui_event(
                event_queue_ptr,
                UiEventType::PointerDown,
                entity,
                target,
                event_position,
                [0.0, 0.0],
                button,
            );
        }

        if let Some(button) = pointer_up {
            if let Some(target) = state.pressed_node {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerUp,
                    entity,
                    target,
                    event_position,
                    [0.0, 0.0],
                    button,
                );
                if hovered_node == Some(target) {
                    push_ui_event(
                        event_queue_ptr,
                        UiEventType::Click,
                        entity,
                        target,
                        event_position,
                        [0.0, 0.0],
                        button,
                    );
                }
            }
            state.pressed_node = None;
        }

        for i in 0..state.dom.nodes.len() {
            let idx = i as u32;
            let mut new_state = acacia_ui_style::PseudoState::empty();

            if hovered_node == Some(idx) {
                new_state |= acacia_ui_style::PseudoState::HOVER;
            }
            if any_held && state.pressed_node == Some(idx) {
                new_state |= acacia_ui_style::PseudoState::ACTIVE;
            }

            let node = &state.dom.nodes[i];
            if node.pseudo_state != new_state {
                let _ = node;
                state.dom.nodes[i].pseudo_state = new_state;
                state.dom.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
            }
        }

        // Scroll handling: find the scrollable ancestor of the hovered node
        // and apply the mouse wheel delta.
        if let Some(hovered) = hovered_node {
            if scroll_delta[0] != 0.0 || scroll_delta[1] != 0.0 {
                if let Some(target_idx) = find_scrollable_ancestor(state, hovered) {
                    apply_scroll(state, target_idx, scroll_delta);
                    push_ui_event(
                        event_queue_ptr,
                        UiEventType::Scroll,
                        entity,
                        target_idx,
                        event_position,
                        scroll_delta,
                        0,
                    );
                }
            }
        }
    }
}

/// Walk from `start` up through ancestors to find the nearest node with
/// `overflow: scroll`.
fn find_scrollable_ancestor(state: &UICanvasState, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if state.dom.nodes[idx as usize].computed_style.overflow == Overflow::Scroll {
            return Some(idx);
        }
        current = state.dom.nodes[idx as usize].parent;
    }
    None
}

/// Apply scroll delta to a scrollable node, clamping within content bounds.
fn apply_scroll(state: &mut UICanvasState, node_idx: u32, delta: [f32; 2]) {
    let node = &state.dom.nodes[node_idx as usize];
    let taffy_id = match node.taffy_node {
        Some(id) => id,
        None => return,
    };
    let layout = state.layout_tree.layout(taffy_id);
    let container_w = layout.width;
    let container_h = layout.height;

    // Sum up children content size to determine scroll bounds
    let mut content_w: f32 = 0.0;
    let mut content_h: f32 = 0.0;
    for &child_idx in &node.children {
        if let Some(child_taffy) = state.dom.nodes[child_idx as usize].taffy_node {
            let child_layout = state.layout_tree.layout(child_taffy);
            let right = child_layout.x + child_layout.width;
            let bottom = child_layout.y + child_layout.height;
            content_w = content_w.max(right);
            content_h = content_h.max(bottom);
        }
    }

    let max_scroll_x = (content_w - container_w).max(0.0);
    let max_scroll_y = (content_h - container_h).max(0.0);

    let scroll_speed = 20.0;
    let node = &mut state.dom.nodes[node_idx as usize];
    node.scroll_offset[0] =
        (node.scroll_offset[0] + delta[0] * scroll_speed).clamp(0.0, max_scroll_x);
    node.scroll_offset[1] =
        (node.scroll_offset[1] + delta[1] * scroll_speed).clamp(0.0, max_scroll_y);

    state
        .dom
        .mark_dirty(node_idx, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ui_style::LengthPercentageAuto;

    // -----------------------------------------------------------------------
    // Constrained-width text measurement during layout
    // -----------------------------------------------------------------------

    /// Build a world with a single canvas: a fixed-`width`px column container
    /// holding one text child carrying `text`. The container clamps the width
    /// at which the text wraps. Font resources are installed so the measure
    /// hook can shape.
    fn world_with_text_in_container(width: f32, text: &str) -> (World, acacia_core::Entity) {
        let mut dom = DomTree::new(); // root index 0 ("html")
        dom.nodes[0].computed_style.display = Display::Flex;
        dom.nodes[0].computed_style.flex_direction = acacia_ui_style::FlexDirection::Column;
        dom.nodes[0].computed_style.width = LengthPercentageAuto::Px(width);
        dom.nodes[0].computed_style.height = LengthPercentageAuto::Auto;

        let text_idx = dom.add_node(0, "span");
        dom.nodes[text_idx as usize].text_content = Some(text.to_string());
        dom.nodes[text_idx as usize].computed_style.width = LengthPercentageAuto::Auto;
        dom.nodes[text_idx as usize].computed_style.height = LengthPercentageAuto::Auto;

        let mut layout_tree = LayoutTree::new();
        for i in 0..dom.nodes.len() {
            let style = computed_to_taffy(&dom.nodes[i].computed_style);
            let id = layout_tree.add_node(style, i as u32);
            dom.nodes[i].taffy_node = Some(id);
        }
        for i in 0..dom.nodes.len() {
            for &child in &dom.nodes[i].children {
                if let (Some(p), Some(c)) = (
                    dom.nodes[i].taffy_node,
                    dom.nodes[child as usize].taffy_node,
                ) {
                    layout_tree.add_child(p, c);
                }
            }
        }
        for node in &mut dom.nodes {
            node.dirty = DirtyFlags::all();
        }

        let state = UICanvasState {
            dom,
            layout_tree,
            paint_list: PaintList::new(),
            shaped_text: HashMap::new(),
            shaped_text_keys: HashMap::new(),
            shaped_text_atlas_keys: HashMap::new(),
            measure_cache: HashMap::new(),
            stylesheets: Vec::new(),
            pending_css_keys: Vec::new(),
            css_handles: Vec::new(),
            needs_full_rebuild: false,
            last_layout_size: None,
            render_mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            transitions: HashMap::new(),
            geometry_cache: GeometryCache::new(),
            hovered_node: None,
            pressed_node: None,
            compositor_opacity: HashMap::new(),
        };

        let mut world = World::new();
        world.insert_resource(FontSystem::new());
        world.insert_resource(GlyphAtlas::new());
        world.insert_resource(UiDocumentStore::new());
        let entity = world.spawn();
        world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .insert(entity, state);
        (world, entity)
    }

    fn text_child_idx() -> u32 {
        1
    }

    #[test]
    fn canvas_sync_reuses_entity_scratch_capacity() {
        let (mut world, _) = world_with_text_in_container(100.0, "scratch");
        let mut scratch = UiCanvasSyncScratch::default();
        scratch.active_entities.reserve(64);
        scratch.stale_entities.reserve(64);
        let active_capacity = scratch.active_entities.capacity();
        let stale_capacity = scratch.stale_entities.capacity();
        world.insert_resource(scratch);

        ui_canvas_sync_system(&mut world);

        let scratch = world
            .get_resource::<UiCanvasSyncScratch>()
            .expect("canvas sync scratch should be restored after the sync pass");
        assert!(scratch.active_entities.is_empty());
        assert!(scratch.stale_entities.is_empty());
        assert!(scratch.active_entities.capacity() >= active_capacity);
        assert!(scratch.stale_entities.capacity() >= stale_capacity);
    }

    #[test]
    fn paint_reuses_overlay_draw_entry_capacity() {
        let (mut world, _) = world_with_text_in_container(100.0, "paint");
        let mut overlay = UiOverlayDrawList::new();
        overlay.entries.reserve(16);
        let capacity = overlay.entries.capacity();
        world.insert_resource(overlay);

        ui_paint_system(&mut world);

        let overlay = world
            .get_resource::<UiOverlayDrawList>()
            .expect("overlay draw list should be restored after paint");
        assert_eq!(overlay.entries.len(), 1);
        assert!(overlay.entries.capacity() >= capacity);
        assert!(world.get_resource::<UiScreenCameraDrawList>().is_none());
        assert!(world.get_resource::<UiWorldSpaceDrawList>().is_none());
    }

    #[test]
    fn paint_does_not_create_missing_draw_entry_lists() {
        let (mut world, _) = world_with_text_in_container(100.0, "paint");

        ui_paint_system(&mut world);

        assert!(world.get_resource::<UiOverlayDrawList>().is_none());
        assert!(world.get_resource::<UiScreenCameraDrawList>().is_none());
        assert!(world.get_resource::<UiWorldSpaceDrawList>().is_none());
    }

    #[test]
    fn text_wraps_in_narrow_flex_container() {
        // A long string in a narrow container must wrap to multiple lines and
        // stay within the container width; the same string in a wide container
        // stays on one line.
        let long = "the quick brown fox jumps over the lazy dog again and again";

        let (mut narrow_world, narrow_entity) = world_with_text_in_container(60.0, long);
        ui_layout_system(&mut narrow_world);
        let narrow_store = narrow_world.get_resource::<UiDocumentStore>().unwrap();
        let narrow_state = narrow_store.get(narrow_entity).unwrap();
        let narrow_shaped = narrow_state.shaped_text.get(&text_child_idx()).unwrap();

        let (mut wide_world, wide_entity) = world_with_text_in_container(2000.0, long);
        ui_layout_system(&mut wide_world);
        let wide_store = wide_world.get_resource::<UiDocumentStore>().unwrap();
        let wide_state = wide_store.get(wide_entity).unwrap();
        let wide_shaped = wide_state.shaped_text.get(&text_child_idx()).unwrap();

        assert_eq!(
            wide_shaped.lines.len(),
            1,
            "text in a wide container should stay on one line"
        );
        assert!(
            narrow_shaped.lines.len() > 1,
            "text in a 60px container should wrap to multiple lines, got {} line(s)",
            narrow_shaped.lines.len()
        );
        assert!(
            narrow_shaped.width <= 60.0 + 0.5,
            "wrapped text width should not exceed the container, got {}",
            narrow_shaped.width
        );
        // Wrapping to N lines makes the node taller than the single-line case.
        assert!(
            narrow_shaped.height > wide_shaped.height,
            "wrapped text should be taller than single-line text ({} vs {})",
            narrow_shaped.height,
            wide_shaped.height
        );
    }

    #[test]
    fn text_reshapes_when_container_resizes() {
        // Lay out once wide (single line), then narrow the container and rerun
        // layout: the stored shape must follow the new constraint and wrap.
        let long = "the quick brown fox jumps over the lazy dog again and again";
        let (mut world, entity) = world_with_text_in_container(2000.0, long);
        ui_layout_system(&mut world);

        let wide_width = {
            let store = world.get_resource::<UiDocumentStore>().unwrap();
            let shaped = store
                .get(entity)
                .unwrap()
                .shaped_text
                .get(&text_child_idx())
                .unwrap();
            assert_eq!(shaped.lines.len(), 1, "should start on one line when wide");
            shaped.width
        };

        // Shrink the container and mark the tree dirty (parent resize).
        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let state = store.get_mut(entity).unwrap();
            state.dom.nodes[0].computed_style.width = LengthPercentageAuto::Px(60.0);
            let taffy_id = state.dom.nodes[0].taffy_node.unwrap();
            let taffy_style = computed_to_taffy(&state.dom.nodes[0].computed_style);
            state.layout_tree.set_style(taffy_id, taffy_style);
            for node in &mut state.dom.nodes {
                node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
            }
        }
        ui_layout_system(&mut world);

        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let shaped = store
            .get(entity)
            .unwrap()
            .shaped_text
            .get(&text_child_idx())
            .unwrap();
        assert!(
            shaped.lines.len() > 1,
            "text should wrap after the container shrank, got {} line(s)",
            shaped.lines.len()
        );
        assert!(
            shaped.width < wide_width,
            "reshaped width ({}) should follow the narrower constraint (was {})",
            shaped.width,
            wide_width
        );
        assert!(
            shaped.width <= 60.0 + 0.5,
            "reshaped width should not exceed the new container width, got {}",
            shaped.width
        );
    }

    #[test]
    fn measure_cache_reuses_shape_for_same_width() {
        // Probing the same node at the same width bucket twice must not produce
        // a second cache entry: assert the cache holds exactly the buckets we
        // expect after a layout pass and that re-running clean layout is a
        // no-op for the cache.
        let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
        ui_layout_system(&mut world);

        let cache_len_before = {
            let store = world.get_resource::<UiDocumentStore>().unwrap();
            let state = store.get(entity).unwrap();
            // The text child should have a cache entry at its final width bucket.
            let final_width = {
                let taffy_id = state.dom.nodes[text_child_idx() as usize]
                    .taffy_node
                    .unwrap();
                state.layout_tree.layout(taffy_id).width
            };
            let bucket = width_bucket(final_width);
            let key = text_measure_key(
                text_child_idx(),
                bucket,
                state.dom.nodes[text_child_idx() as usize]
                    .text_content
                    .as_deref()
                    .unwrap(),
                &state.dom.nodes[text_child_idx() as usize].computed_style,
            );
            assert!(
                state.measure_cache.contains_key(&key),
                "final-width shape should be cached at bucket {bucket}"
            );
            let entries_for_text = state
                .measure_cache
                .keys()
                .filter(|key| key.node_index == text_child_idx())
                .count();
            // The final reshape reuses the measure bucket (definite width path),
            // so only one bucket is stored for the text node.
            assert_eq!(
                entries_for_text, 1,
                "same final width should reuse the measured bucket, got {entries_for_text} entries"
            );
            state.measure_cache.len()
        };

        // Re-running layout with no dirty nodes leaves the cache untouched.
        ui_layout_system(&mut world);
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert_eq!(
            state.measure_cache.len(),
            cache_len_before,
            "clean re-layout should not change the measure cache"
        );
    }

    #[test]
    fn dirty_same_size_layout_reuses_existing_final_shape() {
        let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
        ui_layout_system(&mut world);

        let (shape_ptr_before, key_before) = {
            let store = world.get_resource::<UiDocumentStore>().unwrap();
            let state = store.get(entity).unwrap();
            let shaped = state.shaped_text.get(&text_child_idx()).unwrap();
            (
                shaped as *const ShapedText as usize,
                state
                    .shaped_text_keys
                    .get(&text_child_idx())
                    .expect("final shape key should be tracked")
                    .clone(),
            )
        };

        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let state = store.get_mut(entity).unwrap();
            for node in &mut state.dom.nodes {
                node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
                node.dirty.insert(DirtyFlags::PAINT_DIRTY);
            }
        }

        ui_layout_system(&mut world);

        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        let shaped = state.shaped_text.get(&text_child_idx()).unwrap();
        let shape_ptr_after = shaped as *const ShapedText as usize;
        assert_eq!(
            shape_ptr_after, shape_ptr_before,
            "unchanged final-width text shape should stay in place across dirty layout"
        );
        assert_eq!(
            state.shaped_text_keys.get(&text_child_idx()),
            Some(&key_before),
            "same final-width shape should retain the same cache key"
        );
    }

    #[test]
    fn text_shaping_skips_already_atlas_resolved_shape() {
        let (mut world, entity) = world_with_text_in_container(120.0, "hello world");
        world.insert_resource(GlyphAtlas::new());
        ui_layout_system(&mut world);
        ui_text_shaping_system(&mut world);

        let first_glyph_x = {
            let store = world.get_resource::<UiDocumentStore>().unwrap();
            let state = store.get(entity).unwrap();
            assert!(
                state.shaped_text_atlas_keys.contains_key(&text_child_idx()),
                "first shaping pass should mark atlas resolution"
            );
            state
                .shaped_text
                .get(&text_child_idx())
                .unwrap()
                .lines
                .first()
                .unwrap()
                .glyphs
                .first()
                .unwrap()
                .x
        };

        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let state = store.get_mut(entity).unwrap();
            state.dom.nodes[text_child_idx() as usize]
                .dirty
                .insert(DirtyFlags::PAINT_DIRTY);
        }

        ui_text_shaping_system(&mut world);

        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        let second_glyph_x = state
            .shaped_text
            .get(&text_child_idx())
            .unwrap()
            .lines
            .first()
            .unwrap()
            .glyphs
            .first()
            .unwrap()
            .x;
        assert_eq!(
            second_glyph_x, first_glyph_x,
            "re-shaping an already atlas-resolved shape must not reapply glyph offsets"
        );
    }

    #[test]
    fn font_asset_sync_discovers_catalog_fonts_once() {
        let first_font = acacia_core::AssetId::new();
        let non_font = acacia_core::AssetId::new();
        let second_font = acacia_core::AssetId::new();

        let mut server = AssetServer::new();
        let mut catalog = acacia_loader::DevelopmentCatalog::new();
        catalog.register(
            first_font,
            "BinaryAsset",
            ".acacia-cache/font.bin",
            Some("assets/fonts/first.ttf"),
        );
        catalog.register(
            non_font,
            "BinaryAsset",
            ".acacia-cache/not-font.bin",
            Some("assets/data/not-font.bin"),
        );
        server.add_catalog(catalog);

        let mut world = World::new();
        world.insert_resource(server);
        world.insert_resource(UiFontAssets::new());

        ui_font_asset_sync_system(&mut world);

        {
            let fonts = world.get_resource::<UiFontAssets>().unwrap();
            assert!(
                fonts.catalog_scanned,
                "font catalog should be marked scanned"
            );
            assert!(
                fonts.handles.contains_key(&first_font),
                "font entry should be requested"
            );
            assert_eq!(
                fonts.handles.len(),
                1,
                "non-font binary entries should not be requested"
            );
        }

        {
            let server = world.get_resource_mut::<AssetServer>().unwrap();
            let mut later_catalog = acacia_loader::DevelopmentCatalog::new();
            later_catalog.register(
                second_font,
                "BinaryAsset",
                ".acacia-cache/second-font.bin",
                Some("assets/fonts/second.otf"),
            );
            server.add_catalog(later_catalog);
        }

        ui_font_asset_sync_system(&mut world);

        let fonts = world.get_resource::<UiFontAssets>().unwrap();
        assert!(
            !fonts.handles.contains_key(&second_font),
            "font discovery is cached and should not rescan every frame"
        );
        assert_eq!(fonts.handles.len(), 1);
    }

    #[test]
    fn replace_canvas_state_document_skips_identical_runtime_snapshot() {
        let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
        ui_layout_system(&mut world);

        let (same_document, cache_len_before) = {
            let store = world.get_resource::<UiDocumentStore>().unwrap();
            let state = store.get(entity).unwrap();
            assert!(
                !state
                    .dom
                    .nodes
                    .iter()
                    .any(|node| node.dirty.contains(DirtyFlags::LAYOUT_DIRTY)),
                "layout pass should clear layout dirtiness before replacement"
            );
            assert!(
                !state.measure_cache.is_empty(),
                "text layout should populate the measure cache"
            );
            (
                crate::document::UIDocument {
                    dom: state.dom.clone(),
                    stylesheets: state.stylesheets.clone(),
                    css_hrefs: Vec::new(),
                },
                state.measure_cache.len(),
            )
        };

        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let state = store.get_mut(entity).unwrap();
            replace_canvas_state_document(state, &same_document);
            assert_eq!(
                state.measure_cache.len(),
                cache_len_before,
                "identical runtime snapshots must preserve shaped text cache"
            );
            assert!(
                !state
                    .dom
                    .nodes
                    .iter()
                    .any(|node| node.dirty.contains(DirtyFlags::LAYOUT_DIRTY)),
                "identical runtime snapshots must not dirty layout"
            );
        }

        let mut changed_document = same_document.clone();
        changed_document.dom.nodes[text_child_idx() as usize].text_content =
            Some("changed text".to_string());
        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let state = store.get_mut(entity).unwrap();
            replace_canvas_state_document(state, &changed_document);
            assert!(
                state.measure_cache.is_empty(),
                "changed runtime snapshots rebuild state and clear stale measure cache"
            );
            assert!(
                state
                    .dom
                    .nodes
                    .iter()
                    .any(|node| node.dirty.contains(DirtyFlags::LAYOUT_DIRTY)),
                "changed runtime snapshots must dirty layout"
            );
        }
    }

    fn scaled_overlay_state(reference_resolution: [f32; 2]) -> UICanvasState {
        let document = crate::parse_ui_document(
            r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
        );
        build_canvas_state_from_doc(
            &document,
            None,
            crate::canvas::RenderMode::ScreenSpaceOverlay,
            CanvasScaleMode::ScaleWithScreenSize,
            PRIMARY_WINDOW_ID,
            0,
            None,
            None,
            reference_resolution,
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            100.0,
            [1.0, 1.0],
            false,
            false,
        )
    }

    #[test]
    fn scaled_overlay_pointer_maps_viewport_position_to_canvas_layout() {
        let state = scaled_overlay_state([1344.0, 768.0]);
        let mut sizes = HashMap::new();
        sizes.insert(PRIMARY_WINDOW_ID, (1024.0, 768.0));

        let mapped = canvas_pointer_position(&state, [512.0, 384.0], &sizes, None, None)
            .expect("pointer should map into screen-space canvas");
        let (layout_width, layout_height) = canvas_layout_size(&state, 1024.0, 768.0);

        assert!((mapped[0] - layout_width * 0.5).abs() < 0.001);
        assert!((mapped[1] - layout_height * 0.5).abs() < 0.001);
        assert!(
            (mapped[0] - 512.0).abs() > 1.0,
            "mismatched aspect ratio must not hit-test in raw viewport coordinates"
        );
    }

    #[test]
    fn overlay_authoring_pointer_maps_preview_rect_to_target_layout() {
        let state = scaled_overlay_state([960.0, 448.0]);
        let camera = acacia_core::Entity::new(42, 0);
        let mut preview = UiScreenCameraAuthoringPreview::default();
        preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
        let sizes = HashMap::new();

        assert_eq!(
            canvas_viewport_size(&state, &sizes, Some(&preview), &HashMap::new()),
            Some((960.0, 448.0))
        );
        assert_eq!(
            screen_space_rect(&state, 1024.0, 768.0, 2.0, Some([120, 80, 600, 280]), None,),
            Some([120, 80, 600, 280])
        );

        let mapped = canvas_pointer_position(&state, [420.0, 220.0], &sizes, Some(&preview), None)
            .expect("pointer inside authoring rect should map");
        assert!((mapped[0] - 480.0).abs() < 0.001);
        assert!((mapped[1] - 224.0).abs() < 0.001);

        assert!(
            canvas_pointer_position(&state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
            "pointer outside authoring rect should not hit the overlay canvas"
        );
    }

    #[test]
    fn screen_camera_authoring_pointer_maps_preview_rect_to_target_layout() {
        let document = crate::parse_ui_document(
            r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
        );
        let camera = acacia_core::Entity::new(42, 0);
        let state = build_canvas_state_from_doc(
            &document,
            None,
            crate::canvas::RenderMode::ScreenSpaceCamera,
            CanvasScaleMode::ScaleWithScreenSize,
            PRIMARY_WINDOW_ID,
            0,
            Some(camera),
            None,
            [960.0, 448.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            100.0,
            [1.0, 1.0],
            false,
            false,
        );
        let mut preview = UiScreenCameraAuthoringPreview::default();
        preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
        let sizes = HashMap::new();

        let mapped = canvas_pointer_position(&state, [420.0, 220.0], &sizes, Some(&preview), None)
            .expect("pointer inside authoring rect should map");
        assert!((mapped[0] - 480.0).abs() < 0.001);
        assert!((mapped[1] - 224.0).abs() < 0.001);

        assert!(
            canvas_pointer_position(&state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
            "pointer outside authoring rect should not hit the canvas"
        );
    }

    #[test]
    fn screen_camera_runtime_pointer_maps_camera_viewport_to_canvas_layout() {
        let document = crate::parse_ui_document(
            r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
        );
        let camera = acacia_core::Entity::new(42, 0);
        let state = build_canvas_state_from_doc(
            &document,
            None,
            crate::canvas::RenderMode::ScreenSpaceCamera,
            CanvasScaleMode::ScaleWithScreenSize,
            PRIMARY_WINDOW_ID,
            0,
            Some(camera),
            None,
            [500.0, 500.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            100.0,
            [1.0, 1.0],
            false,
            false,
        );
        let mut sizes = HashMap::new();
        sizes.insert(PRIMARY_WINDOW_ID, (1000.0, 500.0));

        let mapped = canvas_pointer_position(
            &state,
            [500.0, 250.0],
            &sizes,
            None,
            Some([0.25, 0.0, 0.5, 1.0]),
        )
        .expect("pointer inside runtime camera viewport maps");
        assert!((mapped[0] - 250.0).abs() < 0.001);
        assert!((mapped[1] - 250.0).abs() < 0.001);

        assert!(
            canvas_pointer_position(
                &state,
                [100.0, 250.0],
                &sizes,
                None,
                Some([0.25, 0.0, 0.5, 1.0]),
            )
            .is_none(),
            "pointer outside runtime camera viewport should not hit the canvas"
        );
    }

    #[test]
    fn text_align_offsets_lines_inside_layout_width() {
        assert_eq!(line_text_offset_x(TextAlign::Left, 100.0, 40.0), 0.0);
        assert_eq!(line_text_offset_x(TextAlign::Center, 100.0, 40.0), 30.0);
        assert_eq!(line_text_offset_x(TextAlign::Right, 100.0, 40.0), 60.0);
    }

    #[test]
    fn sprite_image_uvs_rewrite_matching_image_batches() {
        let mut draw_list = UiDrawList::new();
        draw_list.image_instances = vec![
            UiTextInstance {
                position: [0.0, 0.0],
                size: [16.0, 16.0],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, 1.0],
            },
            UiTextInstance {
                position: [16.0, 0.0],
                size: [16.0, 16.0],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, 1.0],
            },
            UiTextInstance {
                position: [32.0, 0.0],
                size: [16.0, 16.0],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, 1.0],
            },
        ];
        draw_list.batches = vec![
            UiBatch {
                kind: BatchKind::Image,
                instance_start: 0,
                instance_count: 2,
                scissor: None,
                image_key: Some("hero".to_string()),
            },
            UiBatch {
                kind: BatchKind::Image,
                instance_start: 2,
                instance_count: 1,
                scissor: None,
                image_key: Some("background".to_string()),
            },
        ];

        let mut sprite_uvs = HashMap::new();
        sprite_uvs.insert(
            "hero".to_string(),
            ResolvedUiImage {
                uv_min: [0.25, 0.5],
                uv_max: [0.5, 0.75],
            },
        );

        let mut instances = Vec::new();
        resolved_ui_image_instances_into(&draw_list, &sprite_uvs, &mut instances);
        assert_eq!(instances[0].uv_min, [0.25, 0.5]);
        assert_eq!(instances[0].uv_max, [0.5, 0.75]);
        assert_eq!(instances[1].uv_min, [0.25, 0.5]);
        assert_eq!(instances[1].uv_max, [0.5, 0.75]);
        assert_eq!(instances[2].uv_min, [0.0, 0.0]);
        assert_eq!(instances[2].uv_max, [1.0, 1.0]);
    }

    #[test]
    fn ui_image_keys_reuses_seen_scratch() {
        let mut draw_list = UiDrawList::new();
        draw_list.batches = vec![
            UiBatch {
                kind: BatchKind::Image,
                instance_start: 0,
                instance_count: 1,
                scissor: None,
                image_key: Some("hero".to_string()),
            },
            UiBatch {
                kind: BatchKind::Image,
                instance_start: 1,
                instance_count: 1,
                scissor: None,
                image_key: Some("hero".to_string()),
            },
            UiBatch {
                kind: BatchKind::Image,
                instance_start: 2,
                instance_count: 0,
                scissor: None,
                image_key: Some("ignored".to_string()),
            },
            UiBatch {
                kind: BatchKind::Rect,
                instance_start: 0,
                instance_count: 1,
                scissor: None,
                image_key: Some("not-image".to_string()),
            },
            UiBatch {
                kind: BatchKind::Image,
                instance_start: 3,
                instance_count: 1,
                scissor: None,
                image_key: Some("background".to_string()),
            },
        ];
        let mut keys = Vec::new();
        let mut seen = HashSet::new();

        ui_image_keys_into(&draw_list, &mut keys, &mut seen);
        let seen_capacity = seen.capacity();
        assert_eq!(keys, vec!["hero".to_string(), "background".to_string()]);
        assert!(seen_capacity >= 2);
        assert!(seen.is_empty());

        keys.clear();
        ui_image_keys_into(&draw_list, &mut keys, &mut seen);
        assert_eq!(keys, vec!["hero".to_string(), "background".to_string()]);
        assert_eq!(seen.capacity(), seen_capacity);
        assert!(seen.is_empty());
    }

    // -----------------------------------------------------------------------
    // External stylesheet loading
    // -----------------------------------------------------------------------

    fn empty_doc(css_hrefs: Vec<String>) -> crate::document::UIDocument {
        crate::document::UIDocument {
            dom: DomTree::new(),
            stylesheets: Vec::new(),
            css_hrefs,
        }
    }

    fn build_test_state(doc: &crate::document::UIDocument, key: Option<&str>) -> UICanvasState {
        build_canvas_state_from_doc(
            doc,
            key,
            crate::canvas::RenderMode::ScreenSpaceOverlay,
            CanvasScaleMode::ConstantPixelSize,
            PRIMARY_WINDOW_ID,
            0,
            None,
            None,
            [960.0, 540.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            100.0,
            [1.0, 1.0],
            true,
            false,
        )
    }

    #[test]
    fn transition_system_reuses_empty_node_scratch() {
        let mut world = World::new();
        let entity = world.spawn();
        let doc = empty_doc(Vec::new());
        let mut state = build_test_state(&doc, None);
        state.transitions.insert(
            0,
            vec![transition::TransitionState {
                property: "opacity".to_string(),
                start_value: transition::AnimatableValue::Float(0.0),
                end_value: transition::AnimatableValue::Float(1.0),
                start_time_secs: -1.0,
                duration_secs: 0.1,
                timing_function: acacia_ui_style::property::TimingFunction::Linear,
            }],
        );
        state.transitions.insert(
            99,
            vec![transition::TransitionState {
                property: "opacity".to_string(),
                start_value: transition::AnimatableValue::Float(0.0),
                end_value: transition::AnimatableValue::Float(1.0),
                start_time_secs: -1.0,
                duration_secs: 0.1,
                timing_function: acacia_ui_style::property::TimingFunction::Linear,
            }],
        );
        let mut store = UiDocumentStore::new();
        store.insert(entity, state);
        world.insert_resource(store);
        world.insert_resource(UiTransitionScratch {
            empty_nodes: Vec::with_capacity(8),
        });
        let original_capacity = world
            .get_resource::<UiTransitionScratch>()
            .unwrap()
            .empty_nodes
            .capacity();

        ui_transition_system(&mut world);

        let scratch = world.get_resource::<UiTransitionScratch>().unwrap();
        assert!(scratch.empty_nodes.is_empty());
        assert_eq!(scratch.empty_nodes.capacity(), original_capacity);
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert!(state.transitions.is_empty());
        assert!(state.dom.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
    }

    #[test]
    fn resolve_css_href_joins_relative_to_document_dir() {
        assert_eq!(
            resolve_css_href("ui/menu.html", "theme.css"),
            "ui/theme.css"
        );
        assert_eq!(
            resolve_css_href("ui/menu.html", "styles/theme.css"),
            "ui/styles/theme.css"
        );
        assert_eq!(resolve_css_href("menu.html", "theme.css"), "theme.css");
    }

    #[test]
    fn resolve_css_href_passes_absolute_hrefs_through() {
        assert_eq!(
            resolve_css_href("ui/menu.html", "assets://theme.css"),
            "assets://theme.css"
        );
        assert_eq!(resolve_css_href("ui/menu.html", "/theme.css"), "theme.css");
    }

    #[test]
    fn build_canvas_state_dedups_css_hrefs() {
        let doc = empty_doc(vec![
            "theme.css".to_string(),
            "theme.css".to_string(),
            "other.css".to_string(),
        ]);
        let state = build_test_state(&doc, Some("ui/menu.html"));
        assert_eq!(
            state.pending_css_keys,
            vec!["ui/theme.css".to_string(), "ui/other.css".to_string()],
            "duplicate hrefs should resolve to a single pending key"
        );
    }

    #[test]
    fn build_canvas_state_drops_css_hrefs_without_document_key() {
        let doc = empty_doc(vec!["theme.css".to_string()]);
        let state = build_test_state(&doc, None);
        assert!(
            state.pending_css_keys.is_empty(),
            "unresolvable document key should drop external stylesheet hrefs"
        );
    }

    #[test]
    fn authored_css_display_rules_resolve_for_preview_state() {
        let doc = crate::parse_ui_document(
            r#"
            <html>
              <head>
                <style>
                  #play-button { display: flex; }
                  #load-button { display: none; }
                </style>
              </head>
              <body>
                <div id="play-button">PLAY</div>
                <div id="load-button">LOAD</div>
              </body>
            </html>
            "#,
        );
        let mut state = build_test_state(&doc, None);

        resolve_styles_for_canvas(&mut state, 0.0);

        let play = state
            .dom
            .query_selector("#play-button")
            .expect("play button");
        let load = state
            .dom
            .query_selector("#load-button")
            .expect("load button");
        assert_eq!(state.dom.node(play).computed_style.display, Display::Flex);
        assert_eq!(state.dom.node(load).computed_style.display, Display::None);
    }

    #[test]
    fn runtime_style_transition_repaints_nested_absolute_panel() {
        let doc = crate::parse_ui_document(
            r##"
            <html>
              <head>
                <style>
                  html, body, #title-screen, #game-screen, #howto { display: flex; }
                  html, body {
                    width: 100%;
                    height: 100%;
                    margin: 0;
                    padding: 0;
                  }
                  body {
                    flex-direction: column;
                  }
                  #title-screen {
                    width: 100%;
                    height: 100%;
                    position: relative;
                    left: 0px;
                    top: 0px;
                    background-color: #ff0000;
                  }
                  #game-screen {
                    width: 100%;
                    height: 100%;
                    position: absolute;
                    left: -2000px;
                    top: 0px;
                    flex-direction: column;
                  }
                  #howto {
                    width: 100px;
                    height: 50px;
                    position: absolute;
                    left: -2000px;
                    top: 10px;
                    background-color: transparent;
                    background-image: url("project://assets/ui/chrome/instructions.png");
                    color: #373737;
                  }
                </style>
              </head>
              <body>
                <div id="title-screen"></div>
                <div id="game-screen">
                  <div id="howto">How to play</div>
                </div>
              </body>
            </html>
            "##,
        );
        let mut state = build_canvas_state_from_doc(
            &doc,
            None,
            crate::canvas::RenderMode::ScreenSpaceOverlay,
            CanvasScaleMode::ScaleWithScreenSize,
            PRIMARY_WINDOW_ID,
            0,
            None,
            None,
            [1344.0, 768.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            100.0,
            [1.0, 1.0],
            true,
            false,
        );
        resolve_styles_for_canvas(&mut state, 0.0);
        let title = state
            .dom
            .query_selector("#title-screen")
            .expect("title screen");
        let game = state
            .dom
            .query_selector("#game-screen")
            .expect("game screen");
        let howto = state.dom.query_selector("#howto").expect("howto");

        set_inline_style_property(&mut state, title, "left", "-2000px");
        set_inline_style_property(&mut state, title, "opacity", "0");
        set_inline_style_property(&mut state, game, "left", "0px");
        set_inline_style_property(&mut state, howto, "left", "253px");
        set_inline_style_property(&mut state, howto, "top", "160px");

        let mut world = World::new();
        world.insert_resource(WindowState {
            width: 2560,
            height: 1440,
            scale_factor: 2.0,
            ..WindowState::default()
        });
        world.insert_resource(UiFrameContext::default());
        world.insert_resource(UiDocumentStore::new());
        world.insert_resource(FontSystem::new());
        world.insert_resource(GlyphAtlas::new());
        world.insert_resource(UiDrawList::new());
        world.insert_resource(UiOverlayDrawList::new());
        world.insert_resource(UiScreenCameraDrawList::new());
        world.insert_resource(UiWorldSpaceDrawList::new());
        let entity = world.spawn();
        world
            .resource_mut::<UiDocumentStore>()
            .insert(entity, state);

        ui_frame_context_system(&mut world);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        ui_text_shaping_system(&mut world);
        ui_paint_system(&mut world);

        let draw_list = world.resource::<UiDrawList>();
        assert!(
            draw_list.image_instances.iter().any(|image| {
                image.position == [253.0, 160.0]
                    && image.size == [100.0, 50.0]
                    && image.color[3] > 0.9
            }),
            "runtime style writes should repaint visible nested image-backed how-to panel, images: {:?}",
            draw_list.image_instances
        );
        assert!(
            draw_list
                .text_instances
                .iter()
                .any(|text| text.position[0] >= 253.0 && text.position[1] >= 160.0),
            "runtime style writes should repaint nested how-to text, text: {:?}",
            draw_list.text_instances
        );
    }

    fn set_inline_style_property(
        state: &mut UICanvasState,
        node_index: u32,
        property: &str,
        value: &str,
    ) {
        let attr_name = format!("style:{property}");
        let node = state.dom.node_mut(node_index);
        if let Some((_, existing)) = node
            .attributes
            .iter_mut()
            .find(|(key, _)| key == &attr_name)
        {
            *existing = value.to_owned();
        } else {
            node.attributes.push((attr_name, value.to_owned()));
        }
        state.dom.mark_dirty(
            node_index,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
    }

    #[test]
    fn css_load_system_drops_unresolvable_pending_key() {
        let mut world = World::new();
        world.insert_resource(UiDocumentStore::new());
        world.insert_resource(AssetServer::new());

        let entity = world.spawn();
        let doc = empty_doc(Vec::new());
        let mut state = build_test_state(&doc, None);
        state.pending_css_keys = vec!["missing/theme.css".to_string()];
        state.pending_css_keys.reserve(4);
        let capacity = state.pending_css_keys.capacity();
        world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .insert(entity, state);

        ui_css_load_system(&mut world);

        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert!(
            state.pending_css_keys.is_empty(),
            "pending key should be drained even when it cannot be resolved"
        );
        assert_eq!(state.pending_css_keys.capacity(), capacity);
        assert!(
            state.css_handles.is_empty(),
            "no handle should be created for an unresolvable key"
        );
    }

    #[test]
    fn css_restyle_system_appends_loaded_sheet_and_marks_dirty() {
        let mut server = AssetServer::new();
        server.register_loader(crate::css_loader::CssLoader);
        let css_id = acacia_core::AssetId::new();
        let handle = server.load_from_bytes::<ExternalStylesheet>(css_id, b".x { color: red; }");
        assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);

        let mut world = World::new();
        world.insert_resource(UiDocumentStore::new());

        let entity = world.spawn();
        let doc = empty_doc(Vec::new());
        let mut state = build_test_state(&doc, None);
        // Start with no dirty flags so the restyle dirtying is observable.
        for node in &mut state.dom.nodes {
            node.dirty = DirtyFlags::empty();
        }
        let inline_count = state.stylesheets.len();
        state.css_handles.push(handle);
        world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .insert(entity, state);

        ui_css_restyle_system(&mut world);

        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert_eq!(
            state.stylesheets.len(),
            inline_count + 1,
            "loaded external sheet should be appended after inline sheets"
        );
        assert!(
            state.css_handles.is_empty(),
            "loaded handle should be removed once consumed"
        );
        assert!(
            state
                .dom
                .node(state.dom.root)
                .dirty
                .contains(DirtyFlags::STYLE_DIRTY),
            "root should be marked STYLE_DIRTY so styles re-resolve"
        );
    }
}
