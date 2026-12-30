use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, AssetState, ClockId, Entity};
use acacia_ecs::{Active, Resource, World};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_node::NodeAsset;
use acacia_ui_api::motion::UIMotionPort;
use acacia_ui_core::node_document::UINodeDocument;
use acacia_ui_layout::DirtyFlags;
use acacia_window::WindowId;

use crate::canvas::{UICanvas, UICanvasMount};
use crate::canvas_state::UIDocumentAssets;
use crate::components::UILayoutState;
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::packages::UIPackageRegistry;

use super::mount::CanvasMount;
use super::window_physical_size_scales_into;

mod mount_cycles;

type CanvasHosts = HashMap<Entity, (WindowId, Option<Entity>)>;

#[derive(Default)]
pub struct UICanvasSyncScratch {
    pub(super) active_entities: HashSet<Entity>,
    pub(super) stale_entities: Vec<Entity>,
    /// Every active canvas's own window and the host it is mounted in, for
    /// the walk to the window a mounted canvas is drawn on.
    hosts: CanvasHosts,
    reported_cycles: BTreeSet<Vec<Entity>>,
    /// Which canvases have already been told about a document that will not
    /// arrive.
    reported_failures: HashSet<(Entity, AssetId)>,
    /// Logical pixels per CSS pixel on each window, for the canvases that
    /// keep a constant physical size.
    physical_scales: HashMap<WindowId, f32>,
    /// The document asset each mounted canvas mounted. A canvas whose
    /// `UICanvas::document_id` names another one is unmounted and mounts that
    /// one as it would a first document.
    mounted_documents: HashMap<Entity, AssetId>,
}

impl Resource for UICanvasSyncScratch {}

pub struct UICanvasBuildConfig {
    pub mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    pub target_window: WindowId,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub target_camera: Option<Entity>,
    pub world_placement: Option<Entity>,
    pub reference_resolution: [f32; 2],
    pub screen_match_mode: crate::canvas::CanvasScreenMatchMode,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
    pub clock: ClockId,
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

struct CanvasUpdate {
    entity: Entity,
    config: UICanvasBuildConfig,
    frame_mode: crate::canvas::CanvasFrameMode,
    integer_scale: bool,
    physical_size_scale: f32,
    mount: Option<UICanvasMount>,
    reloaded: Option<(Arc<NodeAsset>, Option<String>)>,
}

struct CanvasMountPlan {
    entity: Entity,
    document_id: AssetId,
    document: Arc<NodeAsset>,
    ui_document: Arc<UINodeDocument>,
    document_key: Option<String>,
    config: UICanvasBuildConfig,
    frame_mode: crate::canvas::CanvasFrameMode,
    integer_scale: bool,
    physical_size_scale: f32,
    mount: Option<UICanvasMount>,
}

// ---------------------------------------------------------------------------
// Canvas sync: bridges UICanvas entities -> UIDocumentStore
// ---------------------------------------------------------------------------

fn report_unloadable_document(
    reported: &mut HashSet<(Entity, AssetId)>,
    server: Option<&AssetServer>,
    entity: Entity,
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
fn drawn_window(hosts: &CanvasHosts, canvas: Entity) -> Option<WindowId> {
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
    let mut synced_clocks: Vec<(Entity, ClockId)> = Vec::new();
    let mut cleared_canvases: Vec<Entity> = Vec::new();
    let reloaded_assets = reloaded_asset_ids(world);

    if !world.resources().contains::<UICanvasSyncScratch>() {
        world.insert_resource(UICanvasSyncScratch::default());
    }

    let mut to_unmount: Vec<Entity> = Vec::new();
    let mut to_update: Vec<CanvasUpdate> = Vec::new();
    let mut to_mount: Vec<CanvasMountPlan> = Vec::new();

    {
        let resources = world.resources();
        let Some(store) = resources.borrow::<UIDocumentStore>() else {
            return;
        };
        let assets = resources.borrow::<UIDocumentAssets>();
        let server = resources.borrow::<AssetServer>();
        let packages = resources.borrow::<UIPackageRegistry>();
        let mut scratch = resources.borrow_mut::<UICanvasSyncScratch>().expect("inserted above");
        let scratch = &mut *scratch;
        scratch.active_entities.clear();
        scratch.stale_entities.clear();
        scratch.hosts.clear();
        window_physical_size_scales_into(world, &mut scratch.physical_scales);
        world.query_each::<(Entity, &UICanvas, Option<&UICanvasMount>), Active, ()>(|(entity, canvas, mount)| {
            scratch
                .hosts
                .insert(entity, (canvas.target_window, mount.map(|mount| mount.host)));
        });
        let refused = mount_cycles::refuse(&mut scratch.hosts, &mut scratch.reported_cycles);

        world.query_each::<(Entity, &UICanvas, Option<&UICanvasMount>), Active, ()>(|(entity, canvas, mount)| {
            let target_window = drawn_window(&scratch.hosts, entity).unwrap_or(canvas.target_window);
            let mount = mount.copied().filter(|_| !refused.contains(&entity));
            let physical_size_scale = scratch.physical_scales.get(&target_window).copied().unwrap_or(1.0);
            scratch.active_entities.insert(entity);
            let cached = assets.as_deref().and_then(|assets| assets.get(canvas.document_id.id()));
            if cached.is_none() && matches!(canvas.document_id.state(), AssetState::Failed | AssetState::Missing) {
                report_unloadable_document(&mut scratch.reported_failures, server.as_deref(), entity, canvas);
                to_unmount.push(entity);
                return;
            }
            scratch.reported_failures.remove(&(entity, canvas.document_id.id()));

            let mut needs_mount = true;
            if let Some(state) = store.get(entity) {
                let document = canvas.document_id.id();
                let mounted = *scratch.mounted_documents.entry(entity).or_insert(document);
                if mounted != document {
                    to_unmount.push(entity);
                } else {
                    needs_mount = false;
                    let reloaded = if !reloaded_assets.is_empty() && reloaded_assets.contains(&document) {
                        canvas.document_id.get().map(|doc| {
                            let key = server.as_deref().map_or_else(
                                || state.document_key.clone(),
                                |server| server.id_to_path(document).or_else(|| state.document_key.clone()),
                            );
                            (doc, key)
                        })
                    } else {
                        None
                    };
                    to_update.push(CanvasUpdate {
                        entity,
                        config: UICanvasBuildConfig {
                            target_window,
                            ..UICanvasBuildConfig::from_canvas(canvas)
                        },
                        frame_mode: canvas.frame_mode(),
                        integer_scale: canvas.integer_scale(),
                        physical_size_scale,
                        mount,
                        reloaded,
                    });
                }
            }
            if !needs_mount {
                return;
            }

            let cached_document = if canvas.document_id.get().is_none() {
                assets
                    .as_deref()
                    .and_then(|assets| assets.get(canvas.document_id.id()).cloned())
            } else {
                None
            };
            if let Some(doc) = cached_document.as_ref()
                && canvas.document_id.state() == AssetState::NotLoaded
            {
                acacia_loader::engine::handle_set_loading(&canvas.document_id);
                acacia_loader::engine::handle_set_loaded(&canvas.document_id, doc.as_ref().clone());
            }

            let document = canvas.document_id.get().or(cached_document);
            if let Some(doc) = document {
                let parsed = match UINodeDocument::from_node_asset(&doc) {
                    Ok(parsed) => Arc::new(parsed),
                    Err(error) => {
                        tracing::error!(
                            target: "acacia_ui::mount",
                            "refused to mount UI document: {error}"
                        );
                        return;
                    }
                };
                if let Some(refusal) = document_package_refusal(packages.as_deref(), &parsed) {
                    tracing::error!(
                        target: "acacia_ui::mount",
                        "refused to mount UI document: {refusal}"
                    );
                    return;
                }
                let document_key = server
                    .as_deref()
                    .and_then(|server| server.id_to_path(canvas.document_id.id()));
                to_mount.push(CanvasMountPlan {
                    entity,
                    document_id: canvas.document_id.id(),
                    document: doc,
                    ui_document: parsed,
                    document_key,
                    config: UICanvasBuildConfig {
                        target_window,
                        ..UICanvasBuildConfig::from_canvas(canvas)
                    },
                    frame_mode: canvas.frame_mode(),
                    integer_scale: canvas.integer_scale(),
                    physical_size_scale,
                    mount,
                });
            }
        });

        let active = &scratch.active_entities;
        scratch.reported_failures.retain(|(entity, _)| active.contains(entity));
        for (&entity, _) in store.iter() {
            if !scratch.active_entities.contains(&entity) {
                to_unmount.push(entity);
            }
        }
    }

    for entity in to_unmount {
        if UIDocumentStore::unmount(world, entity) {
            cleared_canvases.push(entity);
        }
    }

    for update in to_update {
        UIDocumentStore::with_instance_mut(world, update.entity, |world, state| {
            let old_mode = state.render_mode;
            let old_scale_mode = state.scale_mode;
            let old_target_window = state.target_window;
            let old_reference_resolution = state.reference_resolution;
            let old_screen_match_mode = state.screen_match_mode;
            let old_match_width_or_height = state.match_width_or_height;
            let old_integer_scale = state.integer_scale;
            let old_pixels_per_unit = state.pixels_per_unit;
            let old_world_size = state.world_size;
            let old_world_placement = state.world_placement;
            let old_physical_size_scale = state.physical_size_scale;
            let old_clock = state.clock;
            state.render_mode = update.config.mode;
            state.frame_mode = update.frame_mode;
            state.scale_mode = update.config.scale_mode;
            state.physical_size_scale = update.physical_size_scale;
            state.target_window = update.config.target_window;
            state.sort_layer = update.config.sort_layer;
            state.sort_order = update.config.sort_order;
            state.target_camera = update.config.target_camera;
            state.world_placement = update.config.world_placement;
            state.reference_resolution = update.config.reference_resolution;
            state.screen_match_mode = update.config.screen_match_mode;
            state.match_width_or_height = update.config.match_width_or_height;
            state.integer_scale = update.integer_scale;
            state.pixels_per_unit = update.config.pixels_per_unit;
            state.world_size = update.config.world_size;
            state.depth_test = update.config.depth_test;
            state.face_camera = update.config.face_camera;
            state.clock = update.config.clock;
            if old_clock != state.clock {
                synced_clocks.push((update.entity, state.clock));
            }
            if old_mode != state.render_mode
                || old_scale_mode != state.scale_mode
                || old_target_window != state.target_window
                || old_reference_resolution != state.reference_resolution
                || old_screen_match_mode != state.screen_match_mode
                || old_match_width_or_height != state.match_width_or_height
                || old_integer_scale != state.integer_scale
                || old_pixels_per_unit != state.pixels_per_unit
                || old_world_size != state.world_size
                || old_world_placement != state.world_placement
                || old_physical_size_scale != state.physical_size_scale
            {
                mark_canvas_layout_dirty(world, state);
            }
            if state.mount.map(|current| current.target) != update.mount {
                state.mount = update.mount.map(CanvasMount::new);
                mark_canvas_layout_dirty(world, state);
            }
            if let Some((document, document_key)) = update.reloaded
                && replace_canvas_state_document_with_key(world, state, &document, document_key.as_deref())
            {
                cleared_canvases.push(update.entity);
            }
        });
    }

    for plan in to_mount {
        let mut state = build_canvas_state_from_parsed(
            world,
            plan.entity,
            plan.document,
            plan.ui_document,
            plan.document_key.as_deref(),
            plan.config,
        );
        state.frame_mode = plan.frame_mode;
        state.integer_scale = plan.integer_scale;
        state.physical_size_scale = plan.physical_size_scale;
        state.mount = plan.mount.map(CanvasMount::new);
        UIDocumentStore::mount(world, plan.entity, state);
        if let Some(mut scratch) = world.get_resource_mut::<UICanvasSyncScratch>() {
            scratch.mounted_documents.insert(plan.entity, plan.document_id);
        }
    }

    {
        let resources = world.resources();
        if let (Some(store), Some(mut scratch)) = (
            resources.borrow::<UIDocumentStore>(),
            resources.borrow_mut::<UICanvasSyncScratch>(),
        ) {
            scratch.mounted_documents.retain(|entity, _| store.contains(*entity));
        }
    }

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
pub(super) fn reloaded_asset_ids(world: &World) -> HashSet<AssetId> {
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
fn document_package_refusal(
    packages: Option<&UIPackageRegistry>,
    doc: &UINodeDocument,
) -> Option<crate::packages::UIPackageRefusal> {
    if doc.packages.is_empty() {
        return None;
    }
    match packages {
        Some(packages) => packages.refusal(doc),
        None => UIPackageRegistry::new().refusal(doc),
    }
}

pub fn mark_canvas_layout_dirty(world: &mut World, state: &mut MountedUIInstance) {
    state.mark_all_dirty(world, DirtyFlags::LAYOUT_DIRTY);
}

/// Mount `doc` on `canvas` built to `config`, spawning its ECS element and
/// text entities under `canvas`.
pub fn build_canvas_state_from_doc(
    world: &mut World,
    canvas: Entity,
    doc: &NodeAsset,
    document_key: Option<&str>,
    config: UICanvasBuildConfig,
) -> MountedUIInstance {
    build_canvas_state_from_shared(world, canvas, Arc::new(doc.clone()), document_key, config)
}

/// Mount a document this world already holds under `canvas`, without copying it.
pub fn build_canvas_state_from_shared(
    world: &mut World,
    canvas: Entity,
    document: Arc<NodeAsset>,
    document_key: Option<&str>,
    config: UICanvasBuildConfig,
) -> MountedUIInstance {
    let ui_document = Arc::new(UINodeDocument::from_node_asset(&document).expect("validated UI NodeAsset"));
    build_canvas_state_from_parsed(world, canvas, document, ui_document, document_key, config)
}

pub(crate) fn build_canvas_state_from_parsed(
    world: &mut World,
    canvas: Entity,
    document: Arc<NodeAsset>,
    ui_document: Arc<UINodeDocument>,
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

    let (external_css_keys, stylesheet_link_slots) = resolve_document_css_keys(&ui_document, document_key);
    let pending_css_keys = external_css_keys.clone();
    let external_stylesheets = vec![None; external_css_keys.len()];

    let mut state = MountedUIInstance::mount_parsed(world, canvas, document, ui_document, document_key);
    let nodes = collect_pre_order(world, state.root());
    let initial_taffy: Vec<(Entity, acacia_ui_layout::LayoutStyle, bool, bool)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(&state);
        nodes
            .iter()
            .copied()
            .filter_map(|entity| {
                let computed = view.try_style(entity)?;
                let is_replaced = crate::systems::layout::replaced::is_replaced_node(view, entity);
                let fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(computed);
                let top_layer = state.popups.is_open(entity);
                let mut style = acacia_ui_layout::computed_to_taffy_for_element(computed, is_replaced);
                crate::systems::layout::replaced::center_button_content(view.tag(entity), &mut style);
                Some((entity, style, fixed_cb, top_layer))
            })
            .collect()
    };
    let mut taffy_ids: Vec<(Entity, taffy::NodeId)> = Vec::with_capacity(initial_taffy.len());
    for (entity, style, fixed_cb, top_layer) in initial_taffy {
        let taffy_id = state.layout_tree.add_node(style, entity);
        state
            .layout_tree
            .set_establishes_fixed_containing_block(taffy_id, fixed_cb);
        state.layout_tree.set_top_layer(taffy_id, top_layer);
        taffy_ids.push((entity, taffy_id));
    }
    {
        let mut layouts = world.component_view_mut::<UILayoutState>();
        for (entity, taffy_id) in taffy_ids {
            if let Some(mut layout) = layouts.get_mut(entity) {
                layout.taffy_node = Some(taffy_id);
            }
        }
    }
    if let Some(root_taffy) = world.get::<UILayoutState>(state.root()).and_then(|l| l.taffy_node) {
        state.layout_tree.set_root(root_taffy);
    }
    let inline_layout = {
        let views = UIWorldViews::new(world);
        let view = views.tree_parts(
            state.root(),
            &state.visual_order,
            &state.popups,
            &state.font_metrics,
            state.device_ratio,
        );
        crate::systems::inline_layout::build_inline_layout_state(view, &mut state.layout_tree)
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

/// Replace `state`'s document in place when `doc` differs, despawning the
/// previous ECS element tree and spawning the replacement.
pub fn replace_canvas_state_document(world: &mut World, state: &mut MountedUIInstance, doc: &NodeAsset) -> bool {
    let document_key = state.document_key.clone();
    replace_canvas_state_document_with_key(world, state, doc, document_key.as_deref())
}

pub(super) fn replace_canvas_state_document_with_key(
    world: &mut World,
    state: &mut MountedUIInstance,
    doc: &NodeAsset,
    document_key: Option<&str>,
) -> bool {
    let parsed = match UINodeDocument::from_node_asset(doc) {
        Ok(parsed) => Arc::new(parsed),
        Err(error) => {
            tracing::error!(
                target: "acacia_ui::mount",
                "refused to reload invalid UI document: {error}"
            );
            return false;
        }
    };
    let (external_css_keys, _) = resolve_document_css_keys(&parsed, document_key);
    if canvas_state_document_matches(state, &parsed, &external_css_keys) {
        return false;
    }
    let mut replacement = build_canvas_state_from_parsed(
        world,
        state.canvas,
        Arc::new(doc.clone()),
        parsed,
        document_key,
        UICanvasBuildConfig::from_state(state),
    );
    replacement.adopt_identity_of(state);
    replacement.mount = state.mount;
    replacement.frame_mode = state.frame_mode;
    replacement.integer_scale = state.integer_scale;
    replacement.target_pixel_scale = state.target_pixel_scale;
    replacement.physical_size_scale = state.physical_size_scale;
    replacement.dispatch_queue = Arc::clone(&state.dispatch_queue);
    state.unmount(world);
    *state = replacement;
    true
}

fn canvas_state_document_matches(
    state: &MountedUIInstance,
    doc: &UINodeDocument,
    external_css_keys: &[String],
) -> bool {
    state.ui_document.as_ref() == doc && state.external_css_keys == external_css_keys
}

fn resolve_document_css_keys(doc: &UINodeDocument, document_key: Option<&str>) -> (Vec<String>, Vec<Option<usize>>) {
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

    for (href, slot) in links.iter().zip(&mut slots) {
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

/// Resolve a relative URL against the catalog key of the file it was written in.
pub fn resolve_css_href(document_key: &str, href: &str) -> Option<String> {
    if href.is_empty() || href.starts_with(['#', '$']) {
        return Some(href.to_owned());
    }
    if href.contains("://")
        || href.starts_with('/')
        || href.split_once(':').is_some_and(|(scheme, _)| !scheme.contains('/'))
    {
        return Some(href.trim_start_matches('/').to_string());
    }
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
