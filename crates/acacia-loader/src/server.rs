mod core;
mod loading;
#[cfg(feature = "authoring")]
mod project_imports;
mod reload;
mod residency;

use ::core::any::{Any, TypeId};
use alloc::sync::Arc;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use acacia_app::FrameDemand;
use acacia_core::{Asset, AssetId, AssetTypeId};
use acacia_ecs::Resource;

use crate::catalog::ComposableCatalog;
use crate::error::AssetError;
use crate::eviction::{LruPool, PriorityTier};
use crate::handle::UntypedHandle;
use crate::loader::{AssetLoader, LoadContext};
use crate::provider::AssetProvider;
use crate::registry::{AssetMap, QueueReceiver, QueueSender};

#[cfg(feature = "authoring")]
use self::project_imports::{DropsAssetType, DropsDependency, ProjectImportMount};

// ---------------------------------------------------------------------------
// Type-erased loader wrapper
// ---------------------------------------------------------------------------

trait ErasedLoader: Send + Sync {
    fn load_erased(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Box<dyn Any + Send + Sync>, AssetError>;
}

struct LoaderRegistration {
    loader: Arc<dyn ErasedLoader>,
    type_name: &'static str,
    extensions: Vec<String>,
}

#[derive(Clone)]
struct AssetLoadRecord {
    rust_type_id: TypeId,
    rust_type_name: &'static str,
    asset_type_id: AssetTypeId,
    catalog_type_name: Option<String>,
    registered_type_name: &'static str,
    loader_extension: Option<String>,
}

impl AssetLoadRecord {
    fn display_type_name(&self) -> String {
        match &self.catalog_type_name {
            Some(catalog_type_name) => format!(
                "{} / {} ({:?})",
                catalog_type_name, self.rust_type_name, self.asset_type_id
            ),
            None => format!("{} ({:?})", self.rust_type_name, self.asset_type_id),
        }
    }
}

#[derive(Clone, Copy)]
struct DependencyStarter {
    rust_type_id: TypeId,
    /// Start the load of an asset no handle tracks, if what it reads and
    /// decodes with is found, so that it can fail only when it is read or
    /// decoded. Gives the dependencies its catalog entry names, or `None`
    /// when the load did not start or has failed already.
    start_early: fn(&AssetServer, AssetId) -> Option<Vec<AssetId>>,
    start: fn(&AssetServer, AssetId) -> Result<(), AssetError>,
    #[cfg(feature = "authoring")]
    retry: fn(&AssetServer, AssetId),
}

/// What a provider-backed load of one asset reads and decodes with.
struct LoadSource<'a> {
    entry: &'a crate::catalog::CatalogEntry,
    group: &'a crate::catalog::GroupDescriptor,
    loader: &'a Arc<dyn ErasedLoader>,
    provider: Arc<dyn AssetProvider>,
}

/// What a world does with a stand-in loader for one catalog type.
enum StandIn {
    /// It loads the type, as this Rust type.
    Serves(TypeId),
    /// The type has a loader of its own, or the world requires one.
    Refused,
}

struct FailedGroupAsset;
impl Resource for FailedGroupAsset {}
impl Asset for FailedGroupAsset {
    const TYPE_NAME: &'static str = "FailedGroupAsset";
}

struct LoaderWrapper<L: AssetLoader> {
    loader: L,
}

impl<L: AssetLoader> ErasedLoader for LoaderWrapper<L> {
    fn load_erased(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Box<dyn Any + Send + Sync>, AssetError> {
        let asset = self.loader.load(bytes, ctx)?;
        ctx.resident_footprint = match self.loader.resident_footprint(&asset) {
            crate::ResidentFootprint::Unknown => crate::ResidentFootprint::SerializedEstimate(bytes.len() as u64),
            footprint => footprint,
        };
        Ok(Box::new(asset))
    }
}

// ---------------------------------------------------------------------------
// PendingLoad (dependency tracking)
// ---------------------------------------------------------------------------

/// Sent from provider-backed loads when an asset has dependencies that must
/// finish loading before the parent can transition to `Loaded`.
struct PendingLoad {
    parent_id: AssetId,
    parent_handle: UntypedHandle,
    decoded_data: Box<dyn Any + Send + Sync>,
    resident_footprint: crate::ResidentFootprint,
    dep_ids: Vec<AssetId>,
    asset_type_id: AssetTypeId,
    completion: PendingCompletion,
}

#[derive(Clone)]
struct AssetFrameDemand {
    demand: Arc<OnceLock<FrameDemand>>,
}

impl AssetFrameDemand {
    fn new() -> Self {
        Self {
            demand: Arc::new(OnceLock::new()),
        }
    }

    fn connect(&self, demand: FrameDemand) {
        let _ = self.demand.get_or_init(|| demand);
    }

    fn request_frame(&self) {
        if let Some(demand) = self.demand.get() {
            demand.request_frame();
        }
    }
}

struct AssetWorkSender<T> {
    queue: QueueSender<T>,
    frame_demand: AssetFrameDemand,
}

impl<T> AssetWorkSender<T> {
    fn new(queue: QueueSender<T>, frame_demand: AssetFrameDemand) -> Self {
        Self { queue, frame_demand }
    }

    fn send(&self, value: T) {
        self.queue.send(value);
        self.frame_demand.request_frame();
    }
}

impl<T> Clone for AssetWorkSender<T> {
    fn clone(&self) -> Self {
        Self {
            queue: self.queue.clone(),
            frame_demand: self.frame_demand.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PendingCompletion {
    Load,
    Reload,
}

// ---------------------------------------------------------------------------
// AssetServer
// ---------------------------------------------------------------------------

/// Central loading coordinator. Registers loaders, catalogs, and providers.
/// Issues and coalesces `Handle<T>` references.
///
/// Supports synchronous loading via `load_from_bytes` and provider-backed
/// loading via `load`. Provider-backed loads use an internal Tokio runtime
/// when `async-loading` is enabled and run synchronously otherwise.
pub struct AssetServer {
    catalogs: ComposableCatalog,
    loaders: HashMap<TypeId, Vec<LoaderRegistration>>,
    providers: Vec<Arc<dyn AssetProvider>>,
    handles: AssetMap<AssetId, UntypedHandle>,
    load_records: AssetMap<AssetId, AssetLoadRecord>,
    discovered_dependencies: AssetMap<AssetId, Vec<AssetId>>,
    reported_failures: std::sync::Mutex<HashSet<AssetId>>,
    /// Multi-threaded Tokio runtime for async loads.
    #[cfg(all(not(target_arch = "wasm32"), feature = "async-loading"))]
    runtime: tokio::runtime::Runtime,
    event_tx: AssetWorkSender<AssetEvent>,
    event_rx: QueueReceiver<AssetEvent>,
    frame_demand: AssetFrameDemand,
    #[cfg(feature = "hot-reload")]
    reload_tx: AssetWorkSender<crate::hot_reload::HotReloadRequest>,
    #[cfg(feature = "hot-reload")]
    reload_rx: QueueReceiver<crate::hot_reload::HotReloadRequest>,
    /// Catalog type name -> monomorphized load function for auto-loading dependencies.
    dep_starters: HashMap<String, DependencyStarter>,
    /// Catalog type name -> whether a stand-in loader may serve it. A type
    /// without an entry has no loader at all.
    stand_ins: HashMap<&'static str, StandIn>,
    /// Channel for provider-backed loads to send assets with unresolved dependencies.
    pending_tx: AssetWorkSender<PendingLoad>,
    pending_rx: QueueReceiver<PendingLoad>,
    /// Assets waiting for their dependencies to finish loading.
    pending_completions: std::sync::Mutex<Vec<PendingLoad>>,
    /// LRU eviction pool for unreferenced assets.
    eviction_pool: std::sync::Mutex<LruPool>,
    /// Per-asset priority overrides.
    priorities: AssetMap<AssetId, PriorityTier>,
    #[cfg(feature = "authoring")]
    project_imports: Option<ProjectImportMount>,
    /// The dependencies project imports are mounted without.
    #[cfg(feature = "authoring")]
    dropped_dependencies: Option<Box<DropsDependency>>,
    /// The asset types direct load requests treat as not found.
    #[cfg(feature = "authoring")]
    dropped_asset_types: Option<Box<DropsAssetType>>,
    #[cfg(feature = "authoring")]
    pending_import_refresh: std::sync::Mutex<HashSet<AssetId>>,
    #[cfg(feature = "authoring")]
    active_import_loads: Arc<std::sync::Mutex<HashSet<AssetId>>>,
    residency: Arc<crate::memory::ResidencyLedger>,
}

impl Resource for AssetServer {}

fn pending_dependency_cycle_ids<'a>(pending: impl IntoIterator<Item = (AssetId, &'a [AssetId])>) -> HashSet<AssetId> {
    let pending_deps: HashMap<AssetId, &'a [AssetId]> = pending.into_iter().collect();
    let mut in_cycle = HashSet::new();
    let mut visited = HashSet::new();
    let mut stack = Vec::new();

    for (&parent_id, dep_ids) in &pending_deps {
        if in_cycle.contains(&parent_id) {
            continue;
        }
        visited.clear();
        stack.clear();
        stack.extend(
            dep_ids
                .iter()
                .copied()
                .filter(|dep_id| pending_deps.contains_key(dep_id)),
        );

        while let Some(current) = stack.pop() {
            if current == parent_id {
                in_cycle.insert(parent_id);
                in_cycle.extend(visited.iter().copied());
                break;
            }
            if !visited.insert(current) {
                continue;
            }
            if let Some(current_deps) = pending_deps.get(&current) {
                stack.extend(
                    current_deps
                        .iter()
                        .copied()
                        .filter(|dep_id| pending_deps.contains_key(dep_id)),
                );
            }
        }
    }

    in_cycle
}

/// Sort `ids` in the order of their text and drop the repeats. The text of an
/// id is its bytes in hexadecimal, so the bytes sort the same and need no
/// string.
fn normalize_asset_ids(ids: &mut Vec<AssetId>) {
    ids.sort_unstable_by_key(AssetId::value);
    ids.dedup();
}

fn catalog_entry_extension(entry: &crate::catalog::CatalogEntry) -> Option<String> {
    if let Some(fragment) = catalog_entry_fragment(entry) {
        return fragment
            .rsplit_once('.')
            .map(|(_, extension)| extension)
            .filter(|extension| !extension.is_empty())
            .map(str::to_string);
    }
    entry.keys.iter().find_map(|key| {
        key.rsplit_once('.')
            .map(|(_, extension)| extension)
            .filter(|extension| !extension.is_empty())
            .map(str::to_string)
    })
}

fn catalog_entry_fragment(entry: &crate::catalog::CatalogEntry) -> Option<&str> {
    entry
        .keys
        .iter()
        .find_map(|key| key.split_once('#').map(|(_, fragment)| fragment))
}

fn catalog_entry_requires_exact_extension(entry: &crate::catalog::CatalogEntry) -> bool {
    catalog_entry_fragment(entry).is_some_and(|fragment| {
        fragment
            .rsplit_once('.')
            .is_some_and(|(_, extension)| !extension.is_empty())
    })
}

impl Default for AssetServer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// AssetEvent
// ---------------------------------------------------------------------------

/// Events emitted by the asset system.
#[derive(Debug, Clone)]
pub enum AssetEvent {
    Loaded {
        id: AssetId,
        type_id: AssetTypeId,
    },
    /// Initial load failure. The handle is transitioned to `Failed`.
    Failed {
        id: AssetId,
        error: Arc<AssetError>,
    },
    /// Hot-reload failure. The previous loaded asset data remains live.
    ReloadFailed {
        id: AssetId,
        error: Arc<AssetError>,
    },
    Unloaded {
        id: AssetId,
    },
    Reloaded {
        id: AssetId,
    },
    Removed {
        id: AssetId,
    },
}

impl acacia_ecs::Event for AssetEvent {}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/server/mod.rs"]
mod tests;
