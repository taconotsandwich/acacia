use alloc::sync::Arc;
use core::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::sync::{PoisonError, RwLock};

use acacia_app::FrameDemand;
use acacia_core::{Asset, AssetId, AssetTypeId};
use acacia_ecs::Resource;

use crate::catalog::{ComposableCatalog, GroupDescriptor, GroupId};
use crate::error::AssetError;
use crate::eviction::{LruPool, PriorityTier};
use crate::group_handle::GroupHandle;
use crate::handle::{Handle, UntypedHandle};
use crate::loader::{AssetLoader, LoadContext};
use crate::provider::AssetProvider;
use crate::registry::{AssetMap, QueueReceiver, QueueSender};

// ---------------------------------------------------------------------------
// Type-erased loader wrapper
// ---------------------------------------------------------------------------

trait ErasedLoader: Send + Sync {
    fn load_erased(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<Box<dyn Any + Send + Sync>, AssetError>;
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
    start: fn(&AssetServer, AssetId) -> Result<(), AssetError>,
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
    fn load_erased(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<Box<dyn Any + Send + Sync>, AssetError> {
        let asset = self.loader.load(bytes, ctx)?;
        Ok(Box::new(asset))
    }
}

#[cfg(feature = "hot-reload")]
fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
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
    dep_ids: Vec<AssetId>,
    asset_type_id: AssetTypeId,
    completion: PendingCompletion,
}

#[derive(Clone)]
struct AssetFrameDemand {
    demand: Arc<RwLock<FrameDemand>>,
}

impl AssetFrameDemand {
    fn new() -> Self {
        Self {
            demand: Arc::new(RwLock::new(FrameDemand::default())),
        }
    }

    fn set(&self, demand: FrameDemand) {
        *self.demand.write().unwrap_or_else(PoisonError::into_inner) = demand;
    }

    fn get(&self) -> FrameDemand {
        self.demand
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn request_frame(&self) {
        self.get().request_frame();
    }
}

// SAFETY: Box<dyn Any + Send + Sync> is Send, UntypedHandle is Send+Sync.
unsafe impl Send for PendingLoad {}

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
    /// Multi-threaded Tokio runtime for async loads.
    #[cfg(all(not(target_arch = "wasm32"), feature = "async-loading"))]
    runtime: tokio::runtime::Runtime,
    event_tx: QueueSender<AssetEvent>,
    event_rx: QueueReceiver<AssetEvent>,
    frame_demand: AssetFrameDemand,
    pending_events: std::sync::Mutex<Vec<AssetEvent>>,
    #[cfg(feature = "hot-reload")]
    reload_requests: std::sync::Mutex<Vec<crate::hot_reload::HotReloadRequest>>,
    /// Catalog type name -> monomorphized load function for auto-loading dependencies.
    dep_starters: HashMap<String, DependencyStarter>,
    /// Channel for provider-backed loads to send assets with unresolved dependencies.
    pending_tx: QueueSender<PendingLoad>,
    pending_rx: QueueReceiver<PendingLoad>,
    /// Assets waiting for their dependencies to finish loading.
    pending_completions: std::sync::Mutex<Vec<PendingLoad>>,
    /// LRU eviction pool for unreferenced assets.
    eviction_pool: std::sync::Mutex<LruPool>,
    /// Per-asset priority overrides.
    priorities: AssetMap<AssetId, PriorityTier>,
}

impl Resource for AssetServer {}

include!("server/core.rs");
include!("server/reload.rs");
include!("server/loading.rs");
include!("server/residency.rs");

fn pending_dependency_cycle_ids<'a>(
    pending: impl IntoIterator<Item = (AssetId, &'a [AssetId])>,
) -> HashSet<AssetId> {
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

fn normalize_asset_ids(ids: &mut Vec<AssetId>) {
    ids.sort_by_key(|id| id.to_string());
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
