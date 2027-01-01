use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{World, WorldTransform2D, WorldTransform3D};
use acacia_editor::play::PlayUICanvasSnapshot;
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::ViewportPalette;
use glam::{Vec2, Vec3};

use crate::viewport_contract::{ViewportDebugStats, ViewportViewMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldViewSurface {
    Editor,
    Runtime,
}

#[derive(Clone, Copy)]
pub struct WorldViewInfo {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub surface: WorldViewSurface,
    pub view_mode: ViewportViewMode,
    pub navigation_overlay_visible: bool,
    /// The colors the view's guides, overlays and gizmos draw with.
    pub palette: ViewportPalette,
}

pub trait WorldViewProjection {
    fn rect_2d(&self) -> Option<[f32; 4]>;
    fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])>;
    fn screen_camera_rect(&self, entity: Entity) -> Option<[u32; 4]>;
    fn viewport_frame_rect(&self) -> Option<[u32; 4]>;
    /// The render-buffer pixel a world point draws at, in 2D or 3D alike,
    /// while it is in front of the camera.
    fn screen_point(&self, world: Vec3) -> Option<[f32; 2]>;
}

pub struct WorldViewContext<'a> {
    pub world: &'a World,
    pub info: WorldViewInfo,
    /// The selected nodes, in the host's selection order: the last is the
    /// active node. Every selected node's guide draws in the accent.
    pub selection: &'a [String],
    pub entity_to_node: &'a HashMap<Entity, String>,
    pub projection: &'a dyn WorldViewProjection,
}

impl WorldViewContext<'_> {
    /// Whether `entity` was loaded from a selected node.
    pub fn is_selected(&self, entity: Entity) -> bool {
        self.entity_to_node
            .get(&entity)
            .is_some_and(|node| self.selection.contains(node))
    }
}

pub trait WorldViewGuidePainter {
    /// Whether the guides of `kind` show: hiding a kind's gizmo group hides
    /// them.
    fn shows(&self, kind: GizmoKind) -> bool;
    fn rectangle_2d(&mut self, view: [f32; 4], transform: &WorldTransform2D, size: Vec2, color: [u8; 4]);
    fn rectangle_3d(&mut self, transform: &WorldTransform3D, size: Vec2, color: [u8; 4]);
    fn segment_3d(&mut self, from: Vec3, to: Vec3, color: [u8; 4]);
    fn screen_rectangle(&mut self, rect: [u32; 4], color: [u8; 4]);
    /// A line `width` render-buffer pixels thick between two buffer pixels.
    fn screen_line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 4]);
    /// A filled disc of `diameter` buffer pixels around a buffer pixel.
    fn screen_disc(&mut self, center: [f32; 2], diameter: f32, color: [u8; 4]);
    /// A ring of outer `diameter` and `thickness` buffer pixels around a
    /// buffer pixel.
    fn screen_ring(&mut self, center: [f32; 2], diameter: f32, thickness: f32, color: [u8; 4]);
}

/// How a pointer press, drag or release reaches a World View extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldViewPointerPhase {
    Press,
    Drag,
    Release,
    /// The gesture ended without a release: the extension drops what it
    /// held.
    Cancel,
}

/// A primary-button pointer event at a render-buffer pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldViewPointer {
    pub phase: WorldViewPointerPhase,
    pub position: [f32; 2],
}

/// What a package's editor session applies for a pointer gesture an
/// extension finished: the package names the session code that reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldViewGesture {
    pub package: &'static str,
    pub payload: serde_json::Value,
}

/// What an extension did with a pointer event.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum WorldViewPointerOutcome {
    /// Not the extension's: the view goes on to its gizmo and picking.
    #[default]
    Ignored,
    /// The extension holds the pointer until the release.
    Captured,
    /// The extension holds the pointer and asks its package's session to
    /// apply a gesture.
    Gesture(WorldViewGesture),
}

/// Where an extension places the World View's move gizmo, in place of the
/// selected node's gizmo: a world point, and the world axes the gizmo may not
/// move it along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldViewGizmoAnchor {
    pub position: Vec3,
    pub locked: [bool; 3],
}

/// How a drag of the gizmo at an extension's anchor reaches the extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldViewGizmoPhase {
    /// The pointer drags the gizmo to a point.
    Drag,
    /// The pointer lets the gizmo go at a point.
    Release,
    /// The drag ended without a release, as Escape ends it: the point is
    /// where the drag began.
    Cancel,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WorldViewAssetStatus {
    pub sprites: usize,
    pub anim_clips: usize,
    pub tilesets: usize,
    pub tile_data: usize,
    pub shape_profiles: usize,
    pub ui_documents: usize,
    pub loading: usize,
    pub failed: usize,
    pub missing: usize,
}

impl WorldViewAssetStatus {
    /// Count how the handles of type `T` that `server` holds for `ids` load:
    /// loading, failed, or missing when it holds none or never loaded one.
    pub fn count_handles<T: acacia_core::Asset>(
        &mut self,
        server: &acacia_loader::AssetServer,
        ids: &HashSet<AssetId>,
    ) {
        for id in ids {
            match server
                .get_handle::<T>(*id)
                .map(|handle| handle.state())
                .unwrap_or(acacia_core::AssetState::Missing)
            {
                acacia_core::AssetState::Loading => self.loading += 1,
                acacia_core::AssetState::Failed => self.failed += 1,
                acacia_core::AssetState::Missing | acacia_core::AssetState::NotLoaded => self.missing += 1,
                acacia_core::AssetState::Loaded => {}
            }
        }
    }

    /// Add the counts the startup render reads to `stats`.
    pub fn add_to_startup_stats(&self, stats: &mut ViewportDebugStats) {
        stats.asset_preload_sprites += self.sprites;
        stats.asset_preload_tilesets += self.tilesets;
        stats.asset_loading += self.loading;
        stats.asset_failed += self.failed;
        stats.asset_missing += self.missing;
    }

    /// Count handles of type `T` for `ids` when `world` has an `AssetServer`,
    /// or count every entry as missing otherwise.
    pub fn count_handles_or_missing<T: acacia_core::Asset>(&mut self, world: &World, ids: &HashSet<AssetId>) {
        match world.get_resource::<acacia_loader::AssetServer>() {
            Some(server) => self.count_handles::<T>(&server, ids),
            None => self.missing += ids.len(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorldViewPickOrder {
    Painter(u128),
}

#[derive(Clone, Copy)]
pub struct WorldViewScreenPreview {
    pub camera: Entity,
    pub rect: [i32; 4],
    pub target_size: [u32; 2],
    pub scale_factor: f32,
}

pub trait WorldViewExtension {
    fn install_counters(&self, _app: &mut acacia_app::App) {}
    fn initialize(&self, _app: &mut acacia_app::App) {}
    fn preload_assets(&self, _world: &World) {}
    fn asset_status(&self, _world: &World) -> WorldViewAssetStatus {
        WorldViewAssetStatus::default()
    }
    fn has_2d_surface(&self, _world: &World) -> bool {
        false
    }
    /// The topmost entity of the 2D layer at world point `point`, with the
    /// order it draws in, among the entities the view loaded from nodes.
    fn pick_2d(&self, _context: &WorldViewContext<'_>, _point: Vec2) -> Option<(WorldViewPickOrder, Entity)> {
        None
    }
    fn sprite_at(&self, _context: &WorldViewContext<'_>, _point: Vec2) -> Option<Entity> {
        None
    }
    fn sprite_corners(&self, _context: &WorldViewContext<'_>, _entity: Entity) -> Option<[Vec2; 4]> {
        None
    }
    fn pick_ray(&self, _context: &WorldViewContext<'_>, _origin: Vec3, _direction: Vec3) -> Option<(f32, Entity)> {
        None
    }
    fn element_at(&self, _context: &WorldViewContext<'_>, _normalized: [f32; 2]) -> Option<String> {
        None
    }
    fn set_ui_selection(&mut self, _id: Option<String>) {}
    fn selection_rect(&self, _world: &World) -> Option<[f32; 4]> {
        None
    }
    fn before_update(&mut self, _world: &mut World, _info: WorldViewInfo) {}
    /// Read what the editor shows into the extension, from the snapshot the
    /// host published: the world the view draws, and which node each entity
    /// was loaded from.
    fn sync_snapshot(
        &mut self,
        _world: &mut World,
        _entity_to_node: &HashMap<Entity, String>,
        _snapshot: &acacia_editor::state::EditorPanelSnapshot,
    ) {
    }
    /// A primary-button pointer event over the view. An extension that
    /// takes a press gets the drag and release that follow.
    fn pointer(&mut self, _context: &WorldViewContext<'_>, _pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        WorldViewPointerOutcome::Ignored
    }
    /// Where the extension places the view's move gizmo. The view draws the
    /// gizmo there instead of on the selected node, takes its hover and its
    /// drags, and reports each move to [`Self::gizmo_moved`]; `None` leaves
    /// the gizmo to the node.
    fn gizmo_anchor(&self, _context: &WorldViewContext<'_>) -> Option<WorldViewGizmoAnchor> {
        None
    }
    /// The gizmo at the extension's anchor moved its point to `position`.
    fn gizmo_moved(
        &mut self,
        _context: &WorldViewContext<'_>,
        _phase: WorldViewGizmoPhase,
        _position: Vec3,
    ) -> WorldViewPointerOutcome {
        WorldViewPointerOutcome::Ignored
    }
    fn navigation_changed(&mut self, _world: &mut World, _info: WorldViewInfo) {}
    fn draw_guides(&self, _context: &WorldViewContext<'_>, _painter: &mut dyn WorldViewGuidePainter) {}
    fn set_screen_preview(&self, _world: &mut World, _preview: Option<WorldViewScreenPreview>) {}
    fn set_project_root(&self, _app: &mut acacia_app::App, _root: &Path) {}
    fn hydrate_assets(
        &self,
        _world: &mut World,
        _store: &WorldViewImportStore,
        _error: &std::cell::RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) {
    }
    fn refresh_assets(
        &self,
        _world: &mut World,
        _store: &WorldViewImportStore,
        _changed: &HashSet<AssetId>,
        _removed: &HashSet<AssetId>,
        _error: &std::cell::RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) {
    }
    /// The components, by descriptor key, whose new values the view may write
    /// to a loaded node in place of loading the world again. A package names
    /// one only when what it draws follows from the component's value: not
    /// when it keeps something of earlier frames that
    /// [`Self::start_over`] leaves, and not when its load does more than add
    /// it to its node.
    fn components_edited_in_place(&self) -> &'static [&'static str] {
        &[]
    }
    /// Start over what the package's components keep from earlier frames, as
    /// a load of the world does: the view calls it before it edits nodes of
    /// the world it shows in place of loading the world again. False when only
    /// a load can; a package that keeps nothing answers true.
    fn start_over(&self, _world: &mut World) -> bool {
        true
    }
    fn restore_ui(
        &mut self,
        _world: &mut World,
        _entity_to_node: &HashMap<Entity, String>,
        _skipped: &mut HashSet<uuid::Uuid>,
        _snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), super::WorldViewError> {
        Ok(())
    }
    fn debug_stats(&self, _world: &World, _status: WorldViewAssetStatus, _stats: &mut ViewportDebugStats) {}
    fn startup_stats(&self, _world: &World, _stats: &mut ViewportDebugStats) {}
}

pub struct WorldViewExtensionProvider {
    pub package: &'static str,
    pub order: u16,
    pub create: fn() -> Box<dyn WorldViewExtension>,
}

pub fn create_world_view_extensions() -> Vec<Box<dyn WorldViewExtension>> {
    let mut providers = acacia_editor_protocol::editor_registry()
        .entries::<WorldViewExtensionProvider>()
        .iter()
        .collect::<Vec<_>>();
    providers.sort_by_key(|provider| (provider.order, provider.package));
    providers.into_iter().map(|provider| (provider.create)()).collect()
}

pub fn resolve_world_view_asset<A: acacia_core::Asset>(
    world: &World,
    handle: &acacia_loader::Handle<A>,
) -> Option<std::sync::Arc<A>> {
    if let Some(asset) = handle.get() {
        return Some(asset);
    }
    let server = world.get_resource::<acacia_loader::AssetServer>()?;
    let canonical = server.get_handle::<A>(handle.id()).or_else(|| {
        server
            .has_catalog_entry(handle.id())
            .then(|| server.load::<A>(handle.id()))
    })?;
    canonical.get()
}

pub fn keep_world_view_hit(best: &mut Option<(WorldViewPickOrder, Entity)>, key: WorldViewPickOrder, entity: Entity) {
    if best.is_none_or(|best| (key, entity) > best) {
        *best = Some((key, entity));
    }
}

/// Insert `id` into `ids` unless it is nil.
pub fn push_world_view_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

/// Collect every non-nil asset id returned by `asset_id` across all components
/// `C` in `world`, including inactive instances.
pub fn collect_world_view_asset_ids<C: acacia_ecs::Component>(
    world: &World,
    mut asset_id: impl FnMut(&C) -> AssetId,
) -> HashSet<AssetId> {
    let mut ids = HashSet::new();
    world.for_each_instance::<C>(acacia_ecs::IncludeInactive, |_, component| {
        push_world_view_asset_id(&mut ids, asset_id(component));
    });
    ids
}

/// Queue asset loads in `world`'s `AssetServer` (if present) for every id in `ids`.
pub fn preload_world_view_assets<A: acacia_core::Asset>(world: &World, ids: impl IntoIterator<Item = AssetId>) {
    if let Some(server) = world.get_resource::<acacia_loader::AssetServer>() {
        for id in ids {
            server.load::<A>(id);
        }
    }
}

/// Collect component asset references, populate `set_count`, and tally handle
/// states into a [`WorldViewAssetStatus`].
pub fn single_world_view_asset_status<C: acacia_ecs::Component, A: acacia_core::Asset>(
    world: &World,
    asset_id: impl FnMut(&C) -> AssetId,
    set_count: impl FnOnce(&mut WorldViewAssetStatus, usize),
) -> WorldViewAssetStatus {
    let ids = collect_world_view_asset_ids::<C>(world, asset_id);
    let mut status = WorldViewAssetStatus::default();
    set_count(&mut status, ids.len());
    status.count_handles_or_missing::<A>(world, &ids);
    status
}

/// Register a per-frame 2D output counter resource reset in `PreRender` and fed
/// from the 2D sprite render output preparers.
pub fn install_2d_output_counters<C: acacia_core::Resource + Default>(
    app: &mut acacia_app::App,
    reset: fn(&mut World),
    collect: fn(&mut World),
) {
    app.add_resource(C::default());
    app.add_exclusive_system(acacia_ecs::Phase::PreRender, reset);
    let mut preparers = app
        .world
        .remove_resource::<acacia_render::RenderOutputPreparers>()
        .unwrap_or_default();
    preparers.register(&["acacia::sprites", "acacia::world_sprites"], collect);
    app.world.insert_resource(preparers);
}

/// Increment `catalog_hits` and `loaded` for `handle` against `server`.
pub fn tally_world_view_asset_handle<A: acacia_core::Asset>(
    server: Option<&acacia_loader::AssetServer>,
    handle: &acacia_loader::Handle<A>,
    catalog_hits: &mut usize,
    loaded: &mut usize,
) {
    let id = handle.id();
    if server.is_some_and(|server| server.has_catalog_entry(id)) {
        *catalog_hits += 1;
    }
    let is_loaded = handle.get().is_some()
        || server
            .and_then(|server| server.get_handle::<A>(id))
            .and_then(|handle| handle.get())
            .is_some();
    if is_loaded {
        *loaded += 1;
    }
}

/// The World View's import generation and target, and the loads of its
/// outputs that did not decode, kept for the editor to import them again from
/// source. Clones share those loads.
#[derive(Clone)]
pub struct WorldViewImportStore {
    pub project_root: std::path::PathBuf,
    pub store: std::sync::Arc<acacia_asset::ProjectImportStore>,
    pub target: acacia_asset::ImportTarget,
    failed_loads: std::sync::Arc<std::sync::Mutex<Vec<acacia_asset::FailedLoad>>>,
}

impl WorldViewImportStore {
    pub fn new(
        project_root: std::path::PathBuf,
        store: std::sync::Arc<acacia_asset::ProjectImportStore>,
        target: acacia_asset::ImportTarget,
    ) -> Self {
        Self {
            project_root,
            store,
            target,
            failed_loads: std::sync::Arc::default(),
        }
    }

    pub fn read(&self, id: AssetId) -> Result<Option<Vec<u8>>, acacia_asset::AssetRegistryError> {
        self.store.read_output(&self.target, id)
    }

    pub fn read_or_record(
        &self,
        id: AssetId,
        error: &std::cell::RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) -> Option<Vec<u8>> {
        match self.read(id) {
            Ok(output) => output,
            Err(read_error) => {
                error.borrow_mut().get_or_insert(read_error);
                None
            }
        }
    }

    /// The outputs a hydrator reads, `error` recording the first that cannot
    /// be read and the ids in `removed` reading none. One that does not
    /// decode is kept as a failed load.
    pub fn artifacts<'a>(
        &'a self,
        error: &'a std::cell::RefCell<Option<acacia_asset::AssetRegistryError>>,
        removed: &'a HashSet<AssetId>,
    ) -> impl acacia_loader::ArtifactReader + 'a {
        WorldViewArtifacts {
            store: self,
            error,
            removed,
        }
    }

    /// Keep the output of `id` as a failed load: its bytes do not decode, for
    /// the reason in `message`.
    pub fn report_undecodable(&self, id: AssetId, message: impl Into<String>) {
        if let Some(failed) = self.store.failed_load(&self.target, id, message) {
            self.report_failed_load(failed);
        }
    }

    /// Keep the loads among `events` whose output of this store did not
    /// decode.
    pub fn report_decode_failures<'a>(&self, events: impl IntoIterator<Item = &'a acacia_loader::AssetEvent>) {
        for failed in acacia_loader::development::decode_failures(events, &self.store, &self.target) {
            self.report_failed_load(failed);
        }
    }

    /// Keep `failed`, a load of this store's output that did not decode.
    pub fn report_failed_load(&self, failed: acacia_asset::FailedLoad) {
        self.failed_loads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(failed);
    }

    /// The failed loads kept since the last call.
    pub fn take_failed_loads(&self) -> Vec<acacia_asset::FailedLoad> {
        std::mem::take(
            &mut *self
                .failed_loads
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

struct WorldViewArtifacts<'a> {
    store: &'a WorldViewImportStore,
    error: &'a std::cell::RefCell<Option<acacia_asset::AssetRegistryError>>,
    removed: &'a HashSet<AssetId>,
}

impl acacia_loader::ArtifactReader for WorldViewArtifacts<'_> {
    fn read(&self, id: AssetId) -> Option<Vec<u8>> {
        if self.removed.contains(&id) {
            return None;
        }
        self.store.read_or_record(id, self.error)
    }

    fn undecodable(&self, id: AssetId, message: String) {
        self.store.report_undecodable(id, message);
    }
}
