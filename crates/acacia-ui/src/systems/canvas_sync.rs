use std::collections::{HashMap, HashSet};

use acacia_ecs::{Resource, World};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_ui_layout::{computed_to_taffy, DirtyFlags, LayoutTree};
use acacia_ui_paint::PaintList;
use acacia_window::WindowId;

use crate::canvas::UICanvas;
use crate::canvas_state::{
    UICanvasState, UiDocumentAssets, UiDocumentStore, UiEventQueue, UiEventType,
};
use crate::dom::{DomNode, DomTree};
use crate::geometry_cache::GeometryCache;

use super::push_ui_event;

#[derive(Default)]
pub(super) struct UiCanvasSyncScratch {
    pub(super) active_entities: HashSet<acacia_core::Entity>,
    pub(super) stale_entities: Vec<acacia_core::Entity>,
}

impl Resource for UiCanvasSyncScratch {}

pub struct UICanvasBuildConfig {
    pub mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    pub target_window: WindowId,
    pub sort_order: i32,
    pub target_camera: Option<acacia_core::Entity>,
    pub world_placement: Option<acacia_core::Entity>,
    pub reference_resolution: [f32; 2],
    pub screen_match_mode: crate::canvas::CanvasScreenMatchMode,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
}

impl UICanvasBuildConfig {
    fn from_canvas(canvas: &UICanvas) -> Self {
        Self {
            mode: canvas.mode,
            scale_mode: canvas.scale_mode,
            target_window: canvas.target_window,
            sort_order: canvas.sort_order,
            target_camera: canvas.target_camera,
            world_placement: canvas.world_placement,
            reference_resolution: canvas.reference_resolution,
            screen_match_mode: canvas.screen_match_mode,
            match_width_or_height: canvas.match_width_or_height,
            pixels_per_unit: canvas.pixels_per_unit,
            world_size: canvas.world_size,
            depth_test: canvas.depth_test,
            face_camera: canvas.face_camera,
        }
    }

    fn from_state(state: &UICanvasState) -> Self {
        Self {
            mode: state.render_mode,
            scale_mode: state.scale_mode,
            target_window: state.target_window,
            sort_order: state.sort_order,
            target_camera: state.target_camera,
            world_placement: state.world_placement,
            reference_resolution: state.reference_resolution,
            screen_match_mode: state.screen_match_mode,
            match_width_or_height: state.match_width_or_height,
            pixels_per_unit: state.pixels_per_unit,
            world_size: state.world_size,
            depth_test: state.depth_test,
            face_camera: state.face_camera,
        }
    }
}

// ---------------------------------------------------------------------------
// Canvas sync: bridges UICanvas entities -> UiDocumentStore
// ---------------------------------------------------------------------------

pub fn ui_canvas_sync_system(world: &mut World) {
    // Snapshot the asset ids that reloaded this frame. A mounted canvas whose
    // bound document asset appears here rebuilds its state from the reloaded
    // content so the running world reflects on-disk edits (hot reload).
    // Collected up front as an owned set so it does not alias the store borrow.
    let reloaded_assets = reloaded_asset_ids(world);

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

            // Hot reload: the bound document asset changed on disk this frame.
            // Rebuild the canvas state from the reloaded content, keeping the
            // just-synced canvas component settings above. This is a no-op when
            // the reloaded document is byte-identical, so unchanged reloads
            // preserve the shaped-text and geometry caches
            // (see `replace_canvas_state_document`).
            if !reloaded_assets.is_empty() && reloaded_assets.contains(&canvas.document.id()) {
                if let Some(document) = canvas.document.get() {
                    let document_key = if server_ptr.is_null() {
                        state.document_key.clone()
                    } else {
                        unsafe { &*server_ptr }
                            .id_to_path(canvas.document.id())
                            .or_else(|| state.document_key.clone())
                    };
                    replace_canvas_state_document_with_key(
                        state,
                        &document,
                        document_key.as_deref(),
                    );
                }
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
        let document = loaded_document.as_deref().or(cached_document.as_deref());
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
                UICanvasBuildConfig::from_canvas(canvas),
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

/// Snapshot the asset ids that emitted an `AssetEvent::Reloaded` this frame.
///
/// Returned as an owned set so it does not alias the borrows the sync pass
/// relies on. Empty when the asset-event type is unregistered (e.g. a UI world
/// assembled without the asset loader plugin), in which case hot reload is a
/// no-op rather than a panic.
pub(super) fn reloaded_asset_ids(world: &World) -> HashSet<acacia_core::AssetId> {
    world
        .read_events::<AssetEvent>()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| match event {
                    AssetEvent::Reloaded { id } => Some(*id),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn mark_canvas_layout_dirty(state: &mut UICanvasState) {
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
    config: UICanvasBuildConfig,
) -> UICanvasState {
    let UICanvasBuildConfig {
        mode,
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
    } = config;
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
    if let Some(root_taffy) = dom.nodes[dom.root as usize].taffy_node {
        layout_tree.set_root(root_taffy);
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
    let external_css_keys = resolve_document_css_keys(doc, document_key);
    let pending_css_keys = external_css_keys.clone();
    let external_stylesheets = vec![None; external_css_keys.len()];

    UICanvasState {
        dom,
        layout_tree,
        paint_list: PaintList::new(),
        shaped_text: HashMap::new(),
        shaped_text_keys: HashMap::new(),
        shaped_text_atlas_keys: HashMap::new(),
        measure_cache: HashMap::new(),
        stylesheets: doc.stylesheets.clone(),
        inline_stylesheet_count: doc.stylesheets.len(),
        document_key: document_key.map(str::to_owned),
        external_css_keys,
        pending_css_keys,
        css_handles: Vec::new(),
        css_asset_orders: HashMap::new(),
        external_stylesheets,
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
        // Runtime control state starts cleared: a freshly built (or reloaded)
        // canvas resets focus/caret to the authored baseline. `checked`/`value`
        // control state rides on DOM attributes, which the document rebuild
        // above already reset to their authored values.
        focused_node: None,
        caret: 0,
        compositor_opacity: HashMap::new(),
    }
}

pub fn replace_canvas_state_document(state: &mut UICanvasState, doc: &crate::document::UIDocument) {
    let document_key = state.document_key.clone();
    replace_canvas_state_document_with_key(state, doc, document_key.as_deref());
}

pub(super) fn replace_canvas_state_document_with_key(
    state: &mut UICanvasState,
    doc: &crate::document::UIDocument,
    document_key: Option<&str>,
) {
    let external_css_keys = resolve_document_css_keys(doc, document_key);
    if canvas_state_document_matches(state, doc, &external_css_keys) {
        return;
    }
    *state = build_canvas_state_from_doc(doc, document_key, UICanvasBuildConfig::from_state(state));
}

fn canvas_state_document_matches(
    state: &UICanvasState,
    doc: &crate::document::UIDocument,
    external_css_keys: &[String],
) -> bool {
    dom_content_matches(&state.dom, &doc.dom)
        && state.inline_stylesheet_count == doc.stylesheets.len()
        && state.stylesheets.get(..state.inline_stylesheet_count) == Some(&doc.stylesheets)
        && state.external_css_keys == external_css_keys
}

fn resolve_document_css_keys(
    doc: &crate::document::UIDocument,
    document_key: Option<&str>,
) -> Vec<String> {
    if doc.css_hrefs.is_empty() {
        return Vec::new();
    }
    let Some(base) = document_key else {
        tracing::warn!(
            "UI document key could not be resolved; dropping {} external stylesheet href(s)",
            doc.css_hrefs.len()
        );
        return Vec::new();
    };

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
pub(super) fn resolve_css_href(document_key: &str, href: &str) -> String {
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
