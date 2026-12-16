use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetState, ClockId};
use acacia_ecs::{Active, Resource, World};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_ui_api::motion::UIMotionPort;
use acacia_ui_api::{
    UIActionModifiers, UIActionMount, UIActionPayloadData, UIEventId, UIEventPhase, UIListenerHostKind,
    UIListenerHosts, UIListenerId,
};
use acacia_ui_layout::DirtyFlags;
use acacia_window::WindowId;

use crate::canvas::{UICanvas, UICanvasMount};
use crate::canvas_state::UIDocumentAssets;
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::packages::UIPackageRegistry;

use super::mount::CanvasMount;
use super::{UIActionSource, push_ui_event, window_physical_size_scales_into};

mod mount_cycles;

type CanvasHosts = HashMap<acacia_core::Entity, (WindowId, Option<acacia_core::Entity>)>;

#[derive(Default)]
pub struct UICanvasSyncScratch {
    pub(super) active_entities: HashSet<acacia_core::Entity>,
    pub(super) stale_entities: Vec<acacia_core::Entity>,
    /// Every active canvas's own window and the host it is mounted in, for
    /// the walk to the window a mounted canvas is drawn on.
    hosts: CanvasHosts,
    reported_cycles: BTreeSet<Vec<acacia_core::Entity>>,
    /// Which canvases have already been told about a document that will not
    /// arrive. This survives frames: a canvas is visited every frame, and
    /// the same refusal sixty times a second is noise rather than diagnosis.
    reported_failures: HashSet<(acacia_core::Entity, acacia_core::AssetId)>,
    /// Logical pixels per CSS pixel on each window, for the canvases that
    /// keep a constant physical size.
    physical_scales: HashMap<WindowId, f32>,
    /// The document asset each mounted canvas mounted. A canvas whose
    /// `UICanvas::document` names another one is unmounted and mounts that
    /// one as it would a first document.
    mounted_documents: HashMap<acacia_core::Entity, acacia_core::AssetId>,
}

impl Resource for UICanvasSyncScratch {}

pub struct UICanvasBuildConfig {
    pub mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    pub target_window: WindowId,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub target_camera: Option<acacia_core::Entity>,
    pub world_placement: Option<acacia_core::Entity>,
    pub reference_resolution: [f32; 2],
    pub screen_match_mode: crate::canvas::CanvasScreenMatchMode,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
    pub clock: acacia_core::ClockId,
}

impl UICanvasBuildConfig {
    pub fn from_canvas(canvas: &UICanvas) -> Self {
        Self {
            mode: canvas.mode,
            scale_mode: canvas.scale_mode,
            target_window: canvas.target_window,
            sort_layer: canvas.sort_layer,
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
            clock: canvas.effective_clock(),
        }
    }

    pub fn from_state(state: &MountedUIInstance) -> Self {
        Self {
            mode: state.render_mode,
            scale_mode: state.scale_mode,
            target_window: state.target_window,
            sort_layer: state.sort_layer,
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
            clock: state.clock,
        }
    }
}

// ---------------------------------------------------------------------------
// Canvas sync: bridges UICanvas entities -> UIDocumentStore
// ---------------------------------------------------------------------------

/// Says once that a canvas is waiting for a document that will not arrive.
///
/// A handle that failed leaves its canvas unmounted, and an unmounted canvas
/// draws nothing: the symptom is a blank window, and the frame that produced
/// it has nothing to say. The loader wrote why; this writes who, and the path
/// that names what to go and fix.
///
/// Once per canvas and document, not once per frame -- a canvas is visited
/// every frame, so the record of what has been said is what keeps a single
/// broken document from filling a log. A canvas re-pointed at a second broken
/// document is a second pair and gets its own line; this runs before the
/// mounted canvases return, so a document deleted out from under one that has
/// already mounted is reported too.
fn report_unloadable_document(
    reported: &mut HashSet<(acacia_core::Entity, acacia_core::AssetId)>,
    server: Option<&AssetServer>,
    entity: acacia_core::Entity,
    canvas: &UICanvas,
) {
    let refusal = match canvas.document_id.state() {
        AssetState::Failed => "failed to load",
        AssetState::Missing => "is missing",
        _ => return,
    };
    let id = canvas.document_id.id();
    if !reported.insert((entity, id)) {
        return;
    }
    let path = server
        .and_then(|server| server.id_to_path(id))
        .unwrap_or_else(|| id.to_string());
    tracing::debug!(
        target: "acacia_ui::mount",
        "UI canvas {entity:?} stays unmounted: its document `{path}` {refusal}"
    );
}

/// The window `canvas` is drawn on: its own, or for a mounted canvas the one
/// its outermost host is drawn on. Cyclic mount edges have already been refused.
fn drawn_window(hosts: &CanvasHosts, canvas: acacia_core::Entity) -> Option<WindowId> {
    let (mut window, mut host) = *hosts.get(&canvas)?;
    for _ in 0..hosts.len() {
        let Some(&(host_window, next)) = host.and_then(|host| hosts.get(&host)) else {
            break;
        };
        window = host_window;
        host = next;
    }
    Some(window)
}

pub fn ui_canvas_sync_system(world: &mut World) {
    crate::motion::ensure_property_port(world);
    let mut synced_clocks: Vec<(acacia_core::Entity, ClockId)> = Vec::new();
    let mut cleared_canvases: Vec<acacia_core::Entity> = Vec::new();
    let mut retired_listeners: Vec<(UIListenerHostKind, UIListenerId)> = Vec::new();
    // Snapshot the asset ids that reloaded this frame. A mounted canvas whose
    // bound document asset appears here rebuilds its state from the reloaded
    // content so the running world reflects on-disk edits (hot reload).
    // Collected up front as an owned set so it does not alias the store borrow.
    let reloaded_assets = reloaded_asset_ids(world);

    if !world.resources().contains::<UICanvasSyncScratch>() {
        world.insert_resource(UICanvasSyncScratch::default());
    }

    {
        let resources = world.resources();
        let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
            return;
        };
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
        let assets = resources.borrow::<UIDocumentAssets>();
        let server = resources.borrow::<AssetServer>();
        let packages = resources.borrow::<UIPackageRegistry>();
        let mut scratch = resources.borrow_mut::<UICanvasSyncScratch>().expect("inserted above");
        let scratch = &mut *scratch;
        scratch.active_entities.clear();
        scratch.stale_entities.clear();
        scratch.hosts.clear();
        window_physical_size_scales_into(world, &mut scratch.physical_scales);
        world.query_each::<(acacia_core::Entity, &UICanvas, Option<&UICanvasMount>), Active, ()>(
            |(entity, canvas, mount)| {
                scratch
                    .hosts
                    .insert(entity, (canvas.target_window, mount.map(|mount| mount.host)));
            },
        );
        let refused = mount_cycles::refuse(&mut scratch.hosts, &mut scratch.reported_cycles);

        world.query_each::<(acacia_core::Entity, &UICanvas, Option<&UICanvasMount>), Active, ()>(
            |(entity, canvas, mount)| {
                let target_window = drawn_window(&scratch.hosts, entity).unwrap_or(canvas.target_window);
                let mount = mount.copied().filter(|_| !refused.contains(&entity));
                let physical_size_scale = scratch.physical_scales.get(&target_window).copied().unwrap_or(1.0);
                scratch.active_entities.insert(entity);
                let cached = assets.as_deref().and_then(|assets| assets.get(canvas.document_id.id()));
                if cached.is_none() && matches!(canvas.document_id.state(), AssetState::Failed | AssetState::Missing) {
                    report_unloadable_document(&mut scratch.reported_failures, server.as_deref(), entity, canvas);
                    scratch.stale_entities.push(entity);
                    return;
                }
                scratch.reported_failures.remove(&(entity, canvas.document_id.id()));

                // A canvas pointed at another document drops the instance it
                // made of the old one, and with it the focus, popups and
                // captures held on that instance's elements, before it mounts
                // the new one below exactly as it would mount a first one.
                if store.contains(entity) {
                    let document = canvas.document_id.id();
                    let mounted = *scratch.mounted_documents.entry(entity).or_insert(document);
                    if mounted != document
                        && let Some(mut state) = store.remove(entity)
                    {
                        retired_listeners.extend(state.code_listeners.drain_handles());
                        cleared_canvases.push(entity);
                        publish_mount(stream.as_mut(), entity, &state, UIEventPhase::End);
                    }
                }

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
                    let old_physical_size_scale = state.physical_size_scale;
                    state.render_mode = canvas.mode;
                    state.scale_mode = canvas.scale_mode;
                    state.physical_size_scale = physical_size_scale;
                    state.target_window = target_window;
                    state.sort_layer = canvas.sort_layer;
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
                    let old_clock = state.clock;
                    state.clock = canvas.effective_clock();
                    if old_clock != state.clock {
                        synced_clocks.push((entity, state.clock));
                    }
                    if old_mode != state.render_mode
                        || old_scale_mode != state.scale_mode
                        || old_target_window != state.target_window
                        || old_reference_resolution != state.reference_resolution
                        || old_screen_match_mode != state.screen_match_mode
                        || old_match_width_or_height != state.match_width_or_height
                        || old_pixels_per_unit != state.pixels_per_unit
                        || old_world_size != state.world_size
                        || old_world_placement != state.world_placement
                        || old_physical_size_scale != state.physical_size_scale
                    {
                        mark_canvas_layout_dirty(state);
                    }
                    if state.mount.map(|current| current.target) != mount {
                        state.mount = mount.map(CanvasMount::new);
                        mark_canvas_layout_dirty(state);
                    }

                    // Hot reload: the bound document asset changed on disk this frame.
                    // Rebuild the canvas state from the reloaded content, keeping the
                    // just-synced canvas component settings above. This is a no-op when
                    // the reloaded document is byte-identical, so unchanged reloads
                    // preserve the shaped-text and geometry caches
                    // (see `replace_canvas_state_document`).
                    if !reloaded_assets.is_empty()
                        && reloaded_assets.contains(&canvas.document_id.id())
                        && let Some(document) = canvas.document_id.get()
                    {
                        let document_key = server.as_deref().map_or_else(
                            || state.document_key.clone(),
                            |server| {
                                server
                                    .id_to_path(canvas.document_id.id())
                                    .or_else(|| state.document_key.clone())
                            },
                        );
                        let mut replaced_listeners = Vec::new();
                        if replace_canvas_state_document_with_key(
                            state,
                            &document,
                            document_key.as_deref(),
                            &mut replaced_listeners,
                        ) {
                            retired_listeners.extend(replaced_listeners);
                            cleared_canvases.push(entity);
                        }
                    }
                    return;
                }

                // If the handle hasn't been loaded yet, try to populate it from the
                // pre-loaded UIDocumentAssets cache.
                let cached_document = if canvas.document_id.get().is_none() {
                    assets
                        .as_deref()
                        .and_then(|assets| assets.get(canvas.document_id.id()).cloned())
                } else {
                    None
                };

                if let Some(doc) = cached_document.as_ref()
                    && canvas.document_id.state() == acacia_core::AssetState::NotLoaded
                {
                    canvas.document_id.set_loading();
                    canvas.document_id.set_loaded(doc.as_ref().clone());
                }

                let loaded_document = canvas.document_id.get();
                let document = loaded_document.as_deref().or(cached_document.as_deref());
                if let Some(doc) = document {
                    // A document names the engine packages its elements need. This
                    // runtime either has them or it does not mount the document at
                    // all: half of a document is not a document.
                    if let Some(refusal) = document_package_refusal(packages.as_deref(), doc) {
                        tracing::error!(
                            target: "acacia_ui::mount",
                            "refused to mount UI document: {refusal}"
                        );
                        return;
                    }
                    // The document's own catalog key anchors relative `<link>` hrefs.
                    let document_key = server
                        .as_deref()
                        .and_then(|server| server.id_to_path(canvas.document_id.id()));
                    let mut state = build_canvas_state_from_doc(
                        doc,
                        document_key.as_deref(),
                        UICanvasBuildConfig {
                            target_window,
                            ..UICanvasBuildConfig::from_canvas(canvas)
                        },
                    );
                    state.physical_size_scale = physical_size_scale;
                    state.mount = mount.map(CanvasMount::new);
                    publish_mount(stream.as_mut(), entity, &state, UIEventPhase::Start);
                    scratch.mounted_documents.insert(entity, canvas.document_id.id());
                    store.insert(entity, state);
                }
            },
        );

        // A canvas that is gone is owed nothing more. Dropping its record bounds
        // the set by the number of live canvases rather than by how many a long
        // session has spawned.
        let active = &scratch.active_entities;
        scratch.reported_failures.retain(|(entity, _)| active.contains(entity));

        scratch.stale_entities.extend(
            store
                .iter()
                .map(|(&entity, _)| entity)
                .filter(|entity| !scratch.active_entities.contains(entity)),
        );
        for entity in scratch.stale_entities.drain(..) {
            if let Some(mut state) = store.remove(entity) {
                retired_listeners.extend(state.code_listeners.drain_handles());
                cleared_canvases.push(entity);
                publish_mount(stream.as_mut(), entity, &state, UIEventPhase::End);
            }
        }
        scratch.mounted_documents.retain(|entity, _| store.contains(*entity));
    }
    notify_retired_listeners(world, &retired_listeners);
    if !cleared_canvases.is_empty() || !synced_clocks.is_empty() {
        let host = world
            .get_resource::<UIMotionPort>()
            .as_deref()
            .copied()
            .map(UIMotionPort::host);
        if let Some(host) = host {
            for canvas in cleared_canvases {
                host.clear_canvas(world, canvas);
            }
            for (canvas, clock) in synced_clocks {
                host.sync_canvas_clock(world, canvas, clock);
            }
        }
    }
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

/// Why this runtime cannot mount `doc`, or `None` when it can.
///
/// A runtime assembled without the package registry has no engine packages, so
/// a document that needs one is refused there too.
fn document_package_refusal(
    packages: Option<&UIPackageRegistry>,
    doc: &acacia_ui_core::CompiledUIDocument,
) -> Option<crate::packages::UIPackageRefusal> {
    if doc.packages().is_empty() {
        return None;
    }
    match packages {
        Some(packages) => packages.refusal(doc),
        None => UIPackageRegistry::new().refusal(doc),
    }
}

/// Publish that `state` mounted on `entity` (`Start`) or was unmounted from it
/// (`End`).
///
/// The instance is the only thing that knows which identities are live, so the
/// generation it was born with is what the action reports. An unmounted
/// instance is dropped after this is published, which is what retires the
/// identities it handed out: nothing else holds them.
fn publish_mount(
    stream: Option<&mut crate::action_events::UIActionSink<'_>>,
    entity: acacia_core::Entity,
    state: &MountedUIInstance,
    phase: UIEventPhase,
) {
    push_ui_event(
        state,
        stream,
        entity,
        mount_action_source(state),
        state.target_window,
        UIEventId::Mount.at(phase),
        UIActionModifiers::EMPTY,
        UIActionPayloadData::Mount(UIActionMount {
            mounted_generation: state.generation(),
        }),
    );
}

fn mount_action_source(state: &MountedUIInstance) -> UIActionSource {
    let root = state.root();
    let target = if super::scroll::is_html_root(state) {
        super::scroll::html_body_child(state, root).unwrap_or(root)
    } else {
        root
    };
    UIActionSource::new(state, target)
}

pub fn mark_canvas_layout_dirty(state: &mut MountedUIInstance) {
    state.mark_all_dirty(DirtyFlags::LAYOUT_DIRTY);
}

/// Mount `doc` on a canvas built to `config`.
///
/// The document is what the author wrote and every mount of it says the same
/// thing, so it is shared rather than copied; everything this canvas makes of
/// it belongs to the instance this returns.
pub fn build_canvas_state_from_doc(
    doc: &acacia_ui_core::CompiledUIDocument,
    document_key: Option<&str>,
    config: UICanvasBuildConfig,
) -> MountedUIInstance {
    build_canvas_state_from_shared(Arc::new(doc.clone()), document_key, config)
}

/// Mount a document this world already holds, without copying it.
pub fn build_canvas_state_from_shared(
    document: Arc<acacia_ui_core::CompiledUIDocument>,
    document_key: Option<&str>,
    config: UICanvasBuildConfig,
) -> MountedUIInstance {
    let UICanvasBuildConfig {
        mode,
        scale_mode,
        target_window,
        sort_layer,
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
        clock,
    } = config;

    // Resolve external `<link>` hrefs into catalog keys relative to the
    // document's own key. Drop them (with a warning) when the document key
    // cannot be resolved, and dedup so each href is requested only once.
    let (external_css_keys, stylesheet_link_slots) = resolve_document_css_keys(&document, document_key);
    let pending_css_keys = external_css_keys.clone();
    let external_stylesheets = vec![None; external_css_keys.len()];

    let mut state = MountedUIInstance::new(document, document_key);
    let mut cursor = 0u32;
    while let Some(idx) = state.next_live_index(cursor) {
        cursor = idx + 1;
        let (style, fixed_cb, top_layer) = {
            let view = state.view();
            let Some(live) = view.live_node(idx) else {
                continue;
            };
            let is_replaced = crate::systems::layout::replaced::is_replaced_node(view, idx);
            let fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(live.style());
            let top_layer = state.popups.is_open(idx);
            let style = acacia_ui_layout::computed_to_taffy_for_element(live.style(), is_replaced);
            (style, fixed_cb, top_layer)
        };
        let taffy_id = state.layout_tree.add_node(style, idx);
        state
            .layout_tree
            .set_establishes_fixed_containing_block(taffy_id, fixed_cb);
        state.layout_tree.set_top_layer(taffy_id, top_layer);
        if let Some(mut live) = state.live_node_mut(idx) {
            live.state_mut().taffy_node = Some(taffy_id);
        }
    }
    let root = state.root();
    if let Some(root_taffy) = state.view().live_node(root).and_then(|live| live.state().taffy_node) {
        state.layout_tree.set_root(root_taffy);
    }
    let inline_layout = {
        let (view, layout_tree, _, _) = state.layout_measure_split_mut();
        crate::systems::inline_layout::build_inline_layout_state(view, layout_tree)
    };
    state.inline_layout = inline_layout;

    state.external_css_keys = external_css_keys;
    state.stylesheet_link_slots = stylesheet_link_slots;
    state.pending_css_keys = pending_css_keys;
    state.external_stylesheets = external_stylesheets;
    state.render_mode = mode;
    state.scale_mode = scale_mode;
    state.target_window = target_window;
    state.sort_layer = sort_layer;
    state.sort_order = sort_order;
    state.target_camera = target_camera;
    state.world_placement = world_placement;
    state.reference_resolution = reference_resolution;
    state.screen_match_mode = screen_match_mode;
    state.match_width_or_height = match_width_or_height;
    state.pixels_per_unit = pixels_per_unit;
    state.world_size = world_size;
    state.depth_test = depth_test;
    state.face_camera = face_camera;
    state.clock = clock;
    state
}

/// Notify registered listener hosts that `listeners` were retired so they drop
/// their callback entries. Call outside any `UIDocumentStore` borrow.
pub fn notify_retired_listeners(world: &mut World, listeners: &[(UIListenerHostKind, UIListenerId)]) {
    if listeners.is_empty() {
        return;
    }
    let hosts = world.get_resource::<UIListenerHosts>().map(|hosts| {
        (
            hosts.get(UIListenerHostKind::Rust),
            hosts.get(UIListenerHostKind::Managed),
        )
    });
    if let Some((rust_host, managed_host)) = hosts {
        for &(kind, listener) in listeners {
            let host = match kind {
                UIListenerHostKind::Rust => rust_host.as_ref(),
                UIListenerHostKind::Managed => managed_host.as_ref(),
            };
            if let Some(host) = host {
                host.remove(world, listener);
            }
        }
    }
}

/// Replace `state`'s document in place when `doc` differs, retiring any
/// listeners installed on the old document and returning them so the caller
/// passes them to [`notify_retired_listeners`] once its `UIDocumentStore`
/// borrow ends.
#[must_use]
pub fn replace_canvas_state_document(
    state: &mut MountedUIInstance,
    doc: &acacia_ui_core::CompiledUIDocument,
) -> Vec<(UIListenerHostKind, UIListenerId)> {
    let document_key = state.document_key.clone();
    let mut retired = Vec::new();
    replace_canvas_state_document_with_key(state, doc, document_key.as_deref(), &mut retired);
    retired
}

pub(super) fn replace_canvas_state_document_with_key(
    state: &mut MountedUIInstance,
    doc: &acacia_ui_core::CompiledUIDocument,
    document_key: Option<&str>,
    retired_listeners: &mut Vec<(UIListenerHostKind, UIListenerId)>,
) -> bool {
    let (external_css_keys, _) = resolve_document_css_keys(doc, document_key);
    if canvas_state_document_matches(state, doc, &external_css_keys) {
        return false;
    }
    let mut replacement = build_canvas_state_from_doc(doc, document_key, UICanvasBuildConfig::from_state(state));
    // The canvas keeps its slot range across the remount, so a handle the
    // previous mount handed out is refused as stale rather than resolving onto
    // whatever node now sits at that index.
    replacement.adopt_identity_of(state);
    replacement.mount = state.mount;
    replacement.physical_size_scale = state.physical_size_scale;
    retired_listeners.extend(state.code_listeners.drain_handles());
    replacement.code_listeners.attach_handles_from(&state.code_listeners);
    *state = replacement;
    true
}

fn canvas_state_document_matches(
    state: &MountedUIInstance,
    doc: &acacia_ui_core::CompiledUIDocument,
    external_css_keys: &[String],
) -> bool {
    state.document.as_ref() == doc && state.external_css_keys == external_css_keys
}

/// The catalog key of every stylesheet `doc` links, each once, and for each
/// link in tree order the slot of its key among them, or `None` for a link
/// whose href resolves to no key.
fn resolve_document_css_keys(
    doc: &acacia_ui_core::CompiledUIDocument,
    document_key: Option<&str>,
) -> (Vec<String>, Vec<Option<usize>>) {
    let links = doc.stylesheet_links();
    let mut keys: Vec<String> = Vec::new();
    let mut slots = vec![None; links.len()];
    if links.is_empty() {
        return (keys, slots);
    }
    let Some(base) = document_key else {
        tracing::warn!(
            "UI document key could not be resolved; dropping {} external stylesheet href(s)",
            links.len()
        );
        return (keys, slots);
    };

    for (link, slot) in links.iter().zip(&mut slots) {
        let href = doc.string(link.href);
        let Some(key) = resolve_css_href(base, href) else {
            tracing::warn!(document = base, href, "UI stylesheet link escapes its asset root");
            continue;
        };
        *slot = Some(match keys.iter().position(|known| *known == key) {
            Some(known) => known,
            None => {
                keys.push(key);
                keys.len() - 1
            }
        });
    }
    (keys, slots)
}

/// Resolve an external stylesheet `href` against the document's own catalog
/// key. Hrefs that are already absolute (`assets://`, `project://`, `asset:`,
/// or a leading `/`) are used as-is; otherwise the href is joined onto the
/// directory portion of the document key.
pub fn resolve_css_href(document_key: &str, href: &str) -> Option<String> {
    if href.contains("://")
        || href.starts_with('/')
        || href.split_once(':').is_some_and(|(scheme, _)| !scheme.contains('/'))
    {
        return Some(href.trim_start_matches('/').to_string());
    }
    // Drop any `#fragment` and keep only the directory of the document key.
    let base_path = document_key.split('#').next().unwrap_or(document_key);
    let (scheme, path) = base_path.split_once("://").unwrap_or(("", base_path));
    let mut parts = path.rsplit_once('/').map_or(Vec::new(), |(dir, _)| {
        dir.split('/').filter(|part| !part.is_empty()).collect::<Vec<_>>()
    });
    let minimum_depth = usize::from(matches!(scheme, "project" | "package") || parts.first() == Some(&"assets"));
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() <= minimum_depth {
                    return None;
                }
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let path = parts.join("/");
    Some(if scheme.is_empty() {
        path
    } else {
        format!("{scheme}://{path}")
    })
}
