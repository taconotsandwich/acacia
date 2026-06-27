use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{Asset, AssetId, AssetTypeId};
use acacia_ecs::Resource;
use dashmap::{mapref::entry::Entry, DashMap};

use crate::catalog::{ComposableCatalog, GroupDescriptor, GroupId};
use crate::error::AssetError;
use crate::eviction::{LruPool, PriorityTier};
use crate::group_handle::GroupHandle;
use crate::handle::{Handle, UntypedHandle};
use crate::loader::{AssetLoader, LoadContext};
use crate::provider::AssetProvider;

// ---------------------------------------------------------------------------
// Type-erased loader wrapper
// ---------------------------------------------------------------------------

trait ErasedLoader: Send + Sync {
    fn load_erased(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<Box<dyn std::any::Any + Send + Sync>, AssetError>;
}

struct LoaderRegistration {
    loader: Arc<dyn ErasedLoader>,
    type_names: Vec<String>,
    extensions: Vec<String>,
}

#[derive(Clone)]
struct AssetLoadRecord {
    rust_type_id: TypeId,
    rust_type_name: &'static str,
    asset_type_id: AssetTypeId,
    catalog_type_name: Option<String>,
    registered_type_names: Vec<String>,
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
impl Asset for FailedGroupAsset {}

struct LoaderWrapper<L: AssetLoader> {
    loader: L,
}

impl<L: AssetLoader> ErasedLoader for LoaderWrapper<L> {
    fn load_erased(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<Box<dyn std::any::Any + Send + Sync>, AssetError> {
        let asset = self.loader.load(bytes, ctx)?;
        Ok(Box::new(asset))
    }
}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.extend(source.drain(..));
    drained
}

// ---------------------------------------------------------------------------
// PendingLoad (dependency tracking)
// ---------------------------------------------------------------------------

/// Sent from async load tasks when an asset has dependencies that must
/// finish loading before the parent can transition to `Loaded`.
struct PendingLoad {
    parent_id: AssetId,
    parent_handle: UntypedHandle,
    decoded_data: Box<dyn Any + Send + Sync>,
    dep_ids: Vec<AssetId>,
    asset_type_id: AssetTypeId,
    completion: PendingCompletion,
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
/// Supports both synchronous loading (via `load_from_bytes`) and async
/// loading (via `load` with catalog/provider, using an internal tokio runtime).
pub struct AssetServer {
    catalogs: ComposableCatalog,
    loaders: HashMap<TypeId, Vec<LoaderRegistration>>,
    providers: Vec<Arc<dyn AssetProvider>>,
    handles: DashMap<AssetId, UntypedHandle>,
    load_records: DashMap<AssetId, AssetLoadRecord>,
    fallbacks: DashMap<TypeId, UntypedHandle>,
    /// Multi-threaded tokio runtime for async loads.
    #[cfg(not(target_arch = "wasm32"))]
    runtime: tokio::runtime::Runtime,
    event_tx: flume::Sender<AssetEvent>,
    event_rx: flume::Receiver<AssetEvent>,
    pending_events: std::sync::Mutex<Vec<AssetEvent>>,
    reload_requests: std::sync::Mutex<Vec<crate::hot_reload::HotReloadRequest>>,
    /// Catalog type name -> monomorphized load function for auto-loading dependencies.
    dep_starters: HashMap<String, DependencyStarter>,
    /// Extension fallback for legacy catalogs that do not provide usable type names.
    extension_dep_starters: HashMap<String, DependencyStarter>,
    /// Channel for async tasks to send assets with unresolved dependencies.
    pending_tx: flume::Sender<PendingLoad>,
    pending_rx: flume::Receiver<PendingLoad>,
    /// Assets waiting for their dependencies to finish loading.
    pending_completions: std::sync::Mutex<Vec<PendingLoad>>,
    /// LRU eviction pool for unreferenced assets.
    eviction_pool: std::sync::Mutex<LruPool>,
    /// Per-asset priority overrides.
    priorities: DashMap<AssetId, PriorityTier>,
}

impl Resource for AssetServer {}

impl AssetServer {
    pub fn new() -> AssetServer {
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("acacia-asset")
            .enable_all()
            .build()
            .expect("failed to create asset runtime");

        let (event_tx, event_rx) = flume::unbounded();
        let (pending_tx, pending_rx) = flume::unbounded();

        AssetServer {
            catalogs: ComposableCatalog::new(),
            loaders: HashMap::new(),
            providers: Vec::new(),
            handles: DashMap::new(),
            load_records: DashMap::new(),
            fallbacks: DashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            runtime,
            event_tx,
            event_rx,
            pending_events: std::sync::Mutex::new(Vec::new()),
            reload_requests: std::sync::Mutex::new(Vec::new()),
            dep_starters: HashMap::new(),
            extension_dep_starters: HashMap::new(),
            pending_tx,
            pending_rx,
            pending_completions: std::sync::Mutex::new(Vec::new()),
            eviction_pool: std::sync::Mutex::new(LruPool::new()),
            priorities: DashMap::new(),
        }
    }

    /// Register a typed asset loader.
    pub fn register_loader<L: AssetLoader>(&mut self, loader: L) {
        let type_id = TypeId::of::<L::Asset>();
        let type_names = registered_type_names::<L::Asset>();
        let extensions: Vec<String> = loader
            .extensions()
            .iter()
            .map(|ext| (*ext).to_string())
            .collect();

        if self.loaders.get(&type_id).is_some_and(|registrations| {
            registrations.iter().any(|registration| {
                registration.type_names == type_names && registration.extensions == extensions
            })
        }) {
            return;
        }

        fn start_dep<T: Asset>(server: &AssetServer, id: AssetId) -> Result<(), AssetError> {
            let handle = server.load::<T>(id);
            if handle.state() == crate::handle::HandleState::Failed {
                let error = handle
                    .error()
                    .as_deref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "dependency failed to start".to_string());
                return Err(AssetError::Provider(error));
            }
            Ok(())
        }

        for &ext in loader.extensions() {
            self.extension_dep_starters.insert(
                ext.to_string(),
                DependencyStarter {
                    rust_type_id: type_id,
                    start: start_dep::<L::Asset>,
                },
            );
        }
        for name in &type_names {
            self.dep_starters.insert(
                name.clone(),
                DependencyStarter {
                    rust_type_id: type_id,
                    start: start_dep::<L::Asset>,
                },
            );
        }
        self.loaders
            .entry(type_id)
            .or_default()
            .push(LoaderRegistration {
                loader: Arc::new(LoaderWrapper { loader }),
                type_names,
                extensions,
            });
    }

    /// Add a catalog for asset resolution.
    pub fn add_catalog(&mut self, catalog: impl crate::catalog::Catalog + 'static) {
        self.catalogs.add(Box::new(catalog));
    }

    /// Add a provider for fetching asset bytes.
    pub fn add_provider(&mut self, provider: impl AssetProvider) {
        self.providers.push(Arc::new(provider));
    }

    /// Load an asset by its `AssetId`. If catalog/provider are available,
    /// the load happens asynchronously on the internal runtime.
    /// Returns an existing handle if this ID is already loading/loaded.
    pub fn load<T: Asset>(&self, id: AssetId) -> Handle<T> {
        let catalog_entry = self.catalogs.resolve_id(id).cloned();
        if let Some(entry) = catalog_entry.as_ref() {
            if let Err(err) = self.ensure_catalog_type_matches::<T>(entry) {
                return self.failed_handle::<T>(id, err);
            }
        }

        let (handle, should_start) = match self.handles.entry(id) {
            Entry::Occupied(existing) => {
                if let Some(typed) = existing.get().typed::<T>() {
                    return typed;
                }
                let actual = self
                    .load_records
                    .get(&id)
                    .map(|record| record.display_type_name())
                    .unwrap_or_else(|| existing.get().asset_type_name().to_string());
                return self.failed_type_mismatch_handle::<T>(id, actual);
            }
            Entry::Vacant(vacant) => {
                let handle = Handle::<T>::new(id);
                let untyped = UntypedHandle::from_typed(&handle);
                vacant.insert(untyped);
                self.record_load::<T>(id, catalog_entry.as_ref());
                (handle, true)
            }
        };

        if should_start {
            self.start_load::<T>(&handle);
        }
        handle
    }

    /// Load an asset by key string.
    pub fn load_key<T: Asset>(&self, key: &str) -> Result<Handle<T>, AssetError> {
        let entry = self
            .resolve_catalog_key(key)
            .ok_or_else(|| AssetError::NotFound(format!("key not found: {key}")))?;
        self.ensure_catalog_type_matches::<T>(entry)?;
        let id = entry.asset_id;
        Ok(self.load::<T>(id))
    }

    /// Load an asset by `assets://` URI, resolving it against `project_root`.
    ///
    /// Maps `assets://path/to/file.png` to `{project_root}/Assets/path/to/file.png`,
    /// reads the file bytes, and loads via `load_from_bytes`.
    pub fn load_uri<T: Asset>(
        &self,
        id: AssetId,
        project_root: &std::path::Path,
        uri: &str,
    ) -> Result<Handle<T>, AssetError> {
        let path = acacia_asset::resolve_assets_uri(project_root, uri)
            .map_err(|e| AssetError::NotFound(e.to_string()))?;
        let bytes = std::fs::read(&path).map_err(AssetError::from)?;
        Ok(self.load_from_bytes::<T>(id, &bytes))
    }

    /// Load an asset synchronously from bytes. Bypasses catalogs/providers.
    pub fn load_from_bytes<T: Asset>(&self, id: AssetId, bytes: &[u8]) -> Handle<T> {
        let catalog_entry = self.catalogs.resolve_id(id).cloned();
        if let Some(entry) = catalog_entry.as_ref() {
            if let Err(err) = self.ensure_catalog_type_matches::<T>(entry) {
                return self.failed_handle::<T>(id, err);
            }
        }

        let (handle, should_load) = match self.handles.entry(id) {
            Entry::Occupied(existing) => {
                if let Some(typed) = existing.get().typed::<T>() {
                    return typed;
                }
                let actual = self
                    .load_records
                    .get(&id)
                    .map(|record| record.display_type_name())
                    .unwrap_or_else(|| existing.get().asset_type_name().to_string());
                return self.failed_type_mismatch_handle::<T>(id, actual);
            }
            Entry::Vacant(vacant) => {
                let handle = Handle::<T>::new(id);
                let untyped = UntypedHandle::from_typed(&handle);
                vacant.insert(untyped);
                self.record_load::<T>(id, catalog_entry.as_ref());
                (handle, true)
            }
        };

        if should_load {
            handle.set_loading();
            self.load_bytes_sync::<T>(&handle, bytes);
        }
        handle
    }

    /// Get an existing handle if one has been created for this ID.
    pub fn get_handle<T: Asset>(&self, id: AssetId) -> Option<Handle<T>> {
        self.handles
            .get(&id)
            .and_then(|entry| entry.value().typed::<T>())
    }

    /// Return true if the catalog can resolve this asset ID.
    pub fn has_catalog_entry(&self, id: AssetId) -> bool {
        self.catalogs.resolve_id(id).is_some()
    }

    /// Resolve an asset by ID and fetch its raw bytes from the catalog's
    /// provider, synchronously. Bypasses the typed loader pipeline — useful
    /// for managed-side asset types (e.g. `AcaciaData` subclasses) whose
    /// deserialization happens in C#/.NET and only needs the raw TOML or
    /// binary blob.
    pub fn fetch_raw_bytes(&self, id: AssetId) -> Result<Vec<u8>, AssetError> {
        let entry = self
            .catalogs
            .resolve_id(id)
            .ok_or_else(|| AssetError::NotFound(format!("asset id not found: {id}")))?;
        let group = self
            .catalogs
            .group_descriptor(entry.content_group)
            .ok_or_else(|| {
                AssetError::NotFound(format!(
                    "group descriptor not found for asset {id} (group {:?})",
                    entry.content_group
                ))
            })?;
        let provider = self.find_provider(group).ok_or_else(|| {
            AssetError::Provider(format!(
                "no provider can serve group {} for asset {id}",
                group.file
            ))
        })?;
        provider.fetch(group, entry)
    }

    /// Look up the first catalog key (typically a file path) for the given asset ID.
    pub fn id_to_path(&self, id: AssetId) -> Option<String> {
        let entry = self.catalogs.resolve_id(id)?;
        entry.keys.first().cloned()
    }

    /// Look up the catalog type name for the given asset ID.
    pub fn type_name_for_id(&self, id: AssetId) -> Option<String> {
        let entry = self.catalogs.resolve_id(id)?;
        Some(entry.type_name.clone())
    }

    /// Count resident (tracked) assets whose registered type name set contains
    /// `type_name`. Backs the script-facing `Assets.ResidentCount<T>()`
    /// diagnostic: it counts every resident asset of the type — authored assets
    /// loaded from the catalog AND anonymous assets minted by scripts (e.g.
    /// `Mesh.Create`), because each load records its asset's registered type
    /// names regardless of whether a catalog entry exists. The load-record map
    /// is kept in lockstep with the live handle map on load/release/eviction, so
    /// this is the true resident count, not a high-water mark.
    pub fn resident_count_by_type_name(&self, type_name: &str) -> usize {
        self.load_records
            .iter()
            .filter(|record| {
                record
                    .value()
                    .registered_type_names
                    .iter()
                    .any(|name| name == type_name)
            })
            .count()
    }

    /// Snapshot of every catalog entry across all registered catalogs.
    ///
    /// Returns owned entries (not references) so callers can drop the
    /// `AssetServer` borrow before re-entering FFI or starting loads — both
    /// of which would conflict with an outstanding borrow on `self`.
    pub fn iter_entries(&self) -> Vec<crate::catalog::CatalogEntry> {
        self.catalogs.all_entries().into_iter().cloned().collect()
    }

    /// Collect catalog asset IDs for entries matching `predicate`.
    ///
    /// This avoids cloning full catalog entries for boot-time scans that only
    /// need stable IDs before dropping the `AssetServer` borrow.
    pub fn entry_ids_matching(
        &self,
        mut predicate: impl FnMut(&crate::catalog::CatalogEntry) -> bool,
    ) -> Vec<AssetId> {
        self.catalogs
            .all_entries()
            .into_iter()
            .filter(|entry| predicate(entry))
            .map(|entry| entry.asset_id)
            .collect()
    }

    /// Return dependency IDs declared for this asset in the catalog.
    pub fn dependencies_of(&self, id: AssetId) -> Vec<AssetId> {
        self.catalogs
            .resolve_id(id)
            .map(|entry| {
                let mut dependencies = entry.dependencies.clone();
                normalize_asset_ids(&mut dependencies);
                dependencies
            })
            .unwrap_or_default()
    }

    /// Return asset IDs whose catalog metadata declares a dependency on `id`.
    pub fn dependents_of(&self, id: AssetId) -> Vec<AssetId> {
        let mut dependents: Vec<AssetId> = self
            .catalogs
            .all_entries()
            .into_iter()
            .filter(|entry| entry.dependencies.contains(&id))
            .map(|entry| entry.asset_id)
            .collect();
        normalize_asset_ids(&mut dependents);
        dependents
    }

    /// Register a fallback asset for type `T`. When `get_or_fallback` is called
    /// for an ID that is not yet loaded, this pre-loaded handle is returned.
    pub fn register_fallback<T: Asset>(&self, data: T) {
        let id = AssetId::new();
        let handle = Handle::<T>::new(id);
        handle.set_loading();
        handle.set_loaded(data);
        let untyped = UntypedHandle::from_typed(&handle);
        self.fallbacks.insert(TypeId::of::<T>(), untyped);
    }

    /// Returns the handle for `id` if it exists and is loaded, otherwise returns
    /// the registered fallback for `T`. If neither exists, creates a new handle
    /// via `load`.
    pub fn get_or_fallback<T: Asset>(&self, id: AssetId) -> Handle<T> {
        if let Some(existing) = self.handles.get(&id) {
            if let Some(entry) = self.catalogs.resolve_id(id) {
                if let Err(err) = self.ensure_catalog_type_matches::<T>(entry) {
                    return self.failed_handle::<T>(id, err);
                }
            }
            if let Some(typed) = existing.value().typed::<T>() {
                return typed;
            }
            let actual = self
                .load_records
                .get(&id)
                .map(|record| record.display_type_name())
                .unwrap_or_else(|| existing.value().asset_type_name().to_string());
            return self.failed_type_mismatch_handle::<T>(id, actual);
        }
        // Not found; return fallback if available.
        if let Some(fb) = self.fallbacks.get(&TypeId::of::<T>()) {
            if let Some(typed) = fb.value().typed::<T>() {
                return typed;
            }
        }
        // No fallback; kick off a real load.
        self.load::<T>(id)
    }

    /// Perform a synchronous reload of the asset identified by `asset_id` using
    /// `new_bytes`. Finds the existing handle, decodes via the registered loader,
    /// swaps in the new data, and pushes a `Reloaded` event.
    ///
    /// Reloads do not currently park decoded data while new dependencies load.
    /// If the reload produces dependencies that are not already loaded, this
    /// returns an error and leaves the existing asset data in place.
    ///
    /// Returns `Ok(())` if the reload succeeded or the asset was not tracked.
    pub fn perform_reload(&self, asset_id: AssetId, new_bytes: &[u8]) -> Result<(), AssetError> {
        let result = self.perform_reload_inner(asset_id, new_bytes);
        if let Err(err) = &result {
            self.push_event_sync(AssetEvent::ReloadFailed {
                id: asset_id,
                error: Arc::new(err.clone_for_event()),
            });
        }
        result
    }

    fn perform_reload_inner(&self, asset_id: AssetId, new_bytes: &[u8]) -> Result<(), AssetError> {
        let untyped = match self.handles.get(&asset_id) {
            Some(h) => h.value().clone(),
            None => return Ok(()),
        };

        let load_record = self
            .load_records
            .get(&asset_id)
            .map(|record| record.clone());
        let rust_type_id = load_record
            .as_ref()
            .map(|record| record.rust_type_id)
            .unwrap_or_else(|| untyped.asset_type_id());

        let catalog_entry = self.catalogs.resolve_id(asset_id);
        if let Some(entry) = catalog_entry {
            self.ensure_reload_catalog_type_matches(entry, load_record.as_ref(), &untyped)?;
        }
        let loader_extension = catalog_entry.and_then(catalog_entry_extension).or_else(|| {
            load_record
                .as_ref()
                .and_then(|record| record.loader_extension.as_deref())
                .map(str::to_string)
        });
        let registration = self
            .loader_registration_for_type(rust_type_id, loader_extension.as_deref())
            .ok_or_else(|| {
                AssetError::NoLoader(format!(
                    "no original loader registered for {}",
                    untyped.asset_type_name()
                ))
            })?;

        let mut ctx = LoadContext::new(asset_id);
        let catalog_dependencies = catalog_entry
            .map(|entry| {
                ctx.extension = catalog_entry_extension(entry);
                entry.dependencies.clone()
            })
            .unwrap_or_default();
        let boxed = registration.loader.load_erased(new_bytes, &mut ctx)?;
        let mut dependencies = catalog_dependencies;
        dependencies.extend(ctx.dependencies);
        normalize_asset_ids(&mut dependencies);
        if !dependencies.is_empty() {
            for &dep_id in &dependencies {
                self.load_dependency(dep_id)?;
            }

            let unloaded: Vec<AssetId> = dependencies
                .iter()
                .copied()
                .filter(|dep_id| {
                    self.handles
                        .get(dep_id)
                        .map(|handle| handle.state() != crate::handle::HandleState::Loaded)
                        .unwrap_or(true)
                })
                .collect();
            if !unloaded.is_empty() {
                let pending = PendingLoad {
                    parent_id: asset_id,
                    parent_handle: untyped,
                    decoded_data: boxed,
                    dep_ids: dependencies,
                    asset_type_id: load_record
                        .as_ref()
                        .map(|record| record.asset_type_id)
                        .unwrap_or(AssetTypeId(0)),
                    completion: PendingCompletion::Reload,
                };
                self.begin_pending_load(pending);
                return Ok(());
            }
        }

        if untyped.erased_reload_with(boxed) {
            self.push_event_sync(AssetEvent::Reloaded { id: asset_id });
            return Ok(());
        }

        Err(AssetError::TypeMismatch {
            id: asset_id,
            requested: registration
                .type_names
                .first()
                .cloned()
                .unwrap_or_else(|| "unknown".to_string()),
            actual: untyped.asset_type_name().to_string(),
        })
    }

    fn loader_registration_for_type(
        &self,
        rust_type_id: TypeId,
        extension: Option<&str>,
    ) -> Option<&LoaderRegistration> {
        let registrations = self.loaders.get(&rust_type_id)?;
        if let Some(extension) = extension {
            if let Some(registration) = registrations
                .iter()
                .find(|registration| registration.extensions.iter().any(|ext| ext == extension))
            {
                return Some(registration);
            }
            if registrations.len() > 1 {
                return None;
            }
        }
        registrations.first()
    }

    fn loader_registration_for_asset<T: Asset>(
        &self,
        entry: Option<&crate::catalog::CatalogEntry>,
    ) -> Option<&LoaderRegistration> {
        let extension = entry.and_then(catalog_entry_extension);
        self.loader_registration_for_type(TypeId::of::<T>(), extension.as_deref())
    }

    /// Drain all pending events, including async completions from the channel.
    pub fn drain_events(&self) -> Vec<AssetEvent> {
        let mut events = self.pending_events.lock().expect("events lock poisoned");
        let mut all = Vec::with_capacity(events.len().saturating_add(self.event_rx.len()));
        all.extend(events.drain(..));
        while let Ok(event) = self.event_rx.try_recv() {
            all.push(event);
        }
        all
    }

    fn push_event_sync(&self, event: AssetEvent) {
        let mut events = self.pending_events.lock().expect("events lock poisoned");
        events.push(event);
    }

    fn resolve_catalog_key(&self, key: &str) -> Option<&crate::catalog::CatalogEntry> {
        if let Some(entry) = self.catalogs.resolve_key(key) {
            return Some(entry);
        }

        let fallback = crate::catalog::project_relative_catalog_key(key)?;
        self.catalogs.resolve_key(&fallback)
    }

    fn ensure_catalog_type_matches<T: Asset>(
        &self,
        entry: &crate::catalog::CatalogEntry,
    ) -> Result<(), AssetError> {
        if entry.type_name.trim().is_empty() {
            return Ok(());
        }

        let type_names = registered_type_names::<T>();
        if type_names.iter().any(|name| name == &entry.type_name) {
            return Ok(());
        }

        Err(AssetError::TypeMismatch {
            id: entry.asset_id,
            requested: type_names[0].clone(),
            actual: entry.type_name.clone(),
        })
    }

    fn failed_handle<T: Asset>(&self, id: AssetId, err: AssetError) -> Handle<T> {
        let handle = Handle::<T>::new(id);
        let err = Arc::new(err);
        handle.set_loading();
        handle.set_failed(Arc::clone(&err));
        self.push_event_sync(AssetEvent::Failed { id, error: err });
        handle
    }

    fn failed_type_mismatch_handle<T: Asset>(&self, id: AssetId, actual: String) -> Handle<T> {
        self.failed_handle::<T>(
            id,
            AssetError::TypeMismatch {
                id,
                requested: registered_type_names::<T>()[0].clone(),
                actual,
            },
        )
    }

    fn failed_group_untyped_handle(&self, id: AssetId, err: AssetError) -> UntypedHandle {
        let handle = Handle::<FailedGroupAsset>::new(id);
        let err = Arc::new(err);
        handle.set_loading();
        handle.set_failed(Arc::clone(&err));
        self.push_event_sync(AssetEvent::Failed { id, error: err });
        UntypedHandle::from_typed(&handle)
    }

    fn ensure_reload_catalog_type_matches(
        &self,
        entry: &crate::catalog::CatalogEntry,
        load_record: Option<&AssetLoadRecord>,
        untyped: &UntypedHandle,
    ) -> Result<(), AssetError> {
        let catalog_type = entry.type_name.trim();
        if catalog_type.is_empty() {
            return Ok(());
        }

        let matches = match load_record {
            Some(record) => record
                .registered_type_names
                .iter()
                .any(|name| name == catalog_type),
            None => {
                let full = untyped.asset_type_name();
                let short = full.rsplit("::").next().unwrap_or(full);
                catalog_type == full || catalog_type == short
            }
        };

        if matches {
            return Ok(());
        }

        Err(AssetError::TypeMismatch {
            id: entry.asset_id,
            requested: load_record
                .and_then(|record| record.registered_type_names.first().cloned())
                .unwrap_or_else(|| untyped.asset_type_name().to_string()),
            actual: catalog_type.to_string(),
        })
    }

    fn append_group_handle_for_entry(
        &self,
        entry: &crate::catalog::CatalogEntry,
        handles: &mut Vec<(AssetId, UntypedHandle)>,
    ) {
        let id = entry.asset_id;
        if let Some(existing) = self.handles.get(&id) {
            match self.dependency_starter_for(entry) {
                Ok(starter) if existing.value().asset_type_id() == starter.rust_type_id => {
                    if existing.value().state() == crate::handle::HandleState::Missing {
                        let handle = self.failed_group_untyped_handle(
                            id,
                            AssetError::NotFound(format!("asset {id} is missing")),
                        );
                        handles.push((id, handle));
                    } else {
                        handles.push((id, existing.value().clone()));
                    }
                }
                Ok(_) => {
                    let actual = self
                        .load_records
                        .get(&id)
                        .map(|record| record.display_type_name())
                        .unwrap_or_else(|| existing.value().asset_type_name().to_string());
                    let handle = self.failed_group_untyped_handle(
                        id,
                        AssetError::TypeMismatch {
                            id,
                            requested: entry.type_name.clone(),
                            actual,
                        },
                    );
                    handles.push((id, handle));
                }
                Err(err) => {
                    let handle = self.failed_group_untyped_handle(id, err);
                    handles.push((id, handle));
                }
            }
            return;
        }

        match self.load_dependency(id) {
            Ok(()) => {
                if let Some(h) = self.handles.get(&id) {
                    handles.push((id, h.value().clone()));
                } else {
                    let handle = self.failed_group_untyped_handle(
                        id,
                        AssetError::Provider(
                            "dependency starter did not create a handle".to_string(),
                        ),
                    );
                    handles.push((id, handle));
                }
            }
            Err(err) => {
                if let Some(h) = self.handles.get(&id) {
                    handles.push((id, h.value().clone()));
                } else {
                    let handle = self.failed_group_untyped_handle(id, err);
                    handles.push((id, handle));
                }
            }
        }
    }

    fn record_load<T: Asset>(&self, id: AssetId, entry: Option<&crate::catalog::CatalogEntry>) {
        self.load_records.insert(
            id,
            AssetLoadRecord {
                rust_type_id: TypeId::of::<T>(),
                rust_type_name: std::any::type_name::<T>(),
                asset_type_id: AssetTypeId::of::<T>(),
                catalog_type_name: entry.and_then(|entry| {
                    let name = entry.type_name.trim();
                    (!name.is_empty()).then(|| name.to_string())
                }),
                loader_extension: entry.and_then(catalog_entry_extension),
                registered_type_names: registered_type_names::<T>(),
            },
        );
    }

    fn start_load<T: Asset>(&self, handle: &Handle<T>) {
        let id = handle.id();
        handle.set_loading();

        let entry = match self.catalogs.resolve_id(id) {
            Some(e) => e.clone(),
            None => {
                let err = Arc::new(AssetError::NotFound(format!("no catalog entry for {id}")));
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
                return;
            }
        };

        let group_desc = match self.catalogs.group_descriptor(entry.content_group) {
            Some(g) => g.clone(),
            None => {
                let err = Arc::new(AssetError::NotFound(format!(
                    "no group descriptor for {:?}",
                    entry.content_group
                )));
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
                return;
            }
        };

        let loader = match self.loader_registration_for_asset::<T>(Some(&entry)) {
            Some(registration) => Arc::clone(&registration.loader),
            None => {
                let err = Arc::new(AssetError::NoLoader(std::any::type_name::<T>().to_string()));
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
                return;
            }
        };

        let provider = self.find_provider(&group_desc);
        let provider = match provider {
            Some(p) => p,
            None => {
                let err = Arc::new(AssetError::Provider(format!(
                    "no provider for group {:?}",
                    group_desc.id
                )));
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
                return;
            }
        };

        let handle_clone = handle.clone();
        let tx = self.event_tx.clone();
        let ptx = self.pending_tx.clone();
        let catalog_dependencies = entry.dependencies.clone();
        let ctx_extension = catalog_entry_extension(&entry);
        let fetch_entry = entry.clone();

        // Inner load step that decodes bytes through the handle + event
        // plumbing.
        let dispatch_loaded = move |bytes_result: Result<Vec<u8>, AssetError>| match bytes_result {
            Ok(bytes) => {
                let mut ctx = LoadContext::new(id);
                ctx.extension = ctx_extension;
                match loader.load_erased(&bytes, &mut ctx) {
                    Ok(boxed) => {
                        let mut dependencies = catalog_dependencies;
                        dependencies.extend(ctx.dependencies);
                        normalize_asset_ids(&mut dependencies);

                        if dependencies.is_empty() {
                            if let Ok(asset) = boxed.downcast::<T>() {
                                handle_clone.set_loaded(*asset);
                                let _ = tx.send(AssetEvent::Loaded {
                                    id,
                                    type_id: AssetTypeId::of::<T>(),
                                });
                            } else {
                                let err = Arc::new(AssetError::Deserialize(
                                    "type mismatch after loading".to_string(),
                                ));
                                handle_clone.set_failed(Arc::clone(&err));
                                let _ = tx.send(AssetEvent::Failed { id, error: err });
                            }
                        } else {
                            let untyped = UntypedHandle::from_typed(&handle_clone);
                            let _ = ptx.send(PendingLoad {
                                parent_id: id,
                                parent_handle: untyped,
                                decoded_data: boxed,
                                dep_ids: dependencies,
                                asset_type_id: AssetTypeId::of::<T>(),
                                completion: PendingCompletion::Load,
                            });
                        }
                    }
                    Err(err) => {
                        let err = Arc::new(err);
                        handle_clone.set_failed(Arc::clone(&err));
                        let _ = tx.send(AssetEvent::Failed { id, error: err });
                    }
                }
            }
            Err(err) => {
                let err = Arc::new(err);
                handle_clone.set_failed(Arc::clone(&err));
                let _ = tx.send(AssetEvent::Failed { id, error: err });
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        {
            self.runtime.spawn(async move {
                let result =
                    tokio::task::spawn_blocking(move || provider.fetch(&group_desc, &fetch_entry))
                        .await;
                let bytes_result = match result {
                    Ok(inner) => inner,
                    Err(join_err) => {
                        Err(AssetError::Provider(format!("task join error: {join_err}")))
                    }
                };
                dispatch_loaded(bytes_result);
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            dispatch_loaded(provider.fetch(&group_desc, &fetch_entry));
        }
    }

    fn load_bytes_sync<T: Asset>(&self, handle: &Handle<T>, bytes: &[u8]) {
        let id = handle.id();
        let catalog_entry = self.catalogs.resolve_id(id);
        let loader = match self.loader_registration_for_asset::<T>(catalog_entry) {
            Some(registration) => &registration.loader,
            None => {
                let err = Arc::new(AssetError::NoLoader(std::any::type_name::<T>().to_string()));
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
                return;
            }
        };

        let mut ctx = LoadContext::new(id);
        let catalog_dependencies = catalog_entry
            .map(|entry| {
                ctx.extension = catalog_entry_extension(entry);
                entry.dependencies.clone()
            })
            .unwrap_or_default();
        match loader.load_erased(bytes, &mut ctx) {
            Ok(boxed) => {
                let mut dependencies = catalog_dependencies;
                dependencies.extend(ctx.dependencies);
                normalize_asset_ids(&mut dependencies);

                if dependencies.is_empty() {
                    if let Ok(asset) = boxed.downcast::<T>() {
                        handle.set_loaded(*asset);
                        self.push_event_sync(AssetEvent::Loaded {
                            id,
                            type_id: AssetTypeId::of::<T>(),
                        });
                    } else {
                        let err = Arc::new(AssetError::Deserialize(
                            "type mismatch after loading".to_string(),
                        ));
                        handle.set_failed(Arc::clone(&err));
                        self.push_event_sync(AssetEvent::Failed { id, error: err });
                    }
                } else {
                    let untyped = UntypedHandle::from_typed(handle);
                    self.begin_pending_load(PendingLoad {
                        parent_id: id,
                        parent_handle: untyped,
                        decoded_data: boxed,
                        dep_ids: dependencies,
                        asset_type_id: AssetTypeId::of::<T>(),
                        completion: PendingCompletion::Load,
                    });
                }
            }
            Err(err) => {
                let err = Arc::new(err);
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
            }
        }
    }

    /// Process pending dependency loads. Called each frame by the tick system.
    ///
    /// 1. Drains newly completed loads that have unresolved dependencies,
    ///    starts loading each dependency, and parks them in pending_completions.
    /// 2. Checks all parked completions: if all deps are `Loaded`, transitions
    ///    the parent to `Loaded`. If any dep `Failed`, transitions parent to `Failed`.
    pub fn process_dependencies(&self) {
        // Phase 1: Drain new pending loads from async tasks.
        while let Ok(pending) = self.pending_rx.try_recv() {
            self.begin_pending_load(pending);
        }

        // Phase 2: Check all parked completions.
        let mut completions = self
            .pending_completions
            .lock()
            .expect("pending_completions lock poisoned");
        let mut i = 0;
        while i < completions.len() {
            let all_loaded = completions[i].dep_ids.iter().all(|dep_id| {
                self.handles
                    .get(dep_id)
                    .map(|h| h.state() == crate::handle::HandleState::Loaded)
                    .unwrap_or(false)
            });
            let any_failed = completions[i].dep_ids.iter().any(|dep_id| {
                self.handles
                    .get(dep_id)
                    .map(|h| h.state() == crate::handle::HandleState::Failed)
                    .unwrap_or(false)
            });
            let any_missing = completions[i].dep_ids.iter().any(|dep_id| {
                self.handles
                    .get(dep_id)
                    .map(|h| h.state() == crate::handle::HandleState::Missing)
                    .unwrap_or(true)
            });

            if all_loaded {
                let pending = completions.swap_remove(i);
                self.complete_pending_load(pending);
            } else if any_failed || any_missing {
                let pending = completions.swap_remove(i);
                let err = Arc::new(AssetError::Provider(
                    "dependency load failed or could not be started".to_string(),
                ));
                self.fail_pending_load(pending, err);
            } else {
                i += 1;
            }
        }

        // Phase 3: Detect cycles among pending completions.
        let in_cycle = pending_dependency_cycle_ids(
            completions
                .iter()
                .map(|pending| (pending.parent_id, pending.dep_ids.as_slice())),
        );
        // Fail all assets involved in cycles.
        completions.retain(|p| {
            if in_cycle.contains(&p.parent_id) {
                let err = Arc::new(AssetError::Provider(format!(
                    "cyclic dependency detected for {}",
                    p.parent_id
                )));
                if p.completion == PendingCompletion::Load {
                    p.parent_handle.erased_set_failed(Arc::clone(&err));
                }
                match p.completion {
                    PendingCompletion::Load => {
                        self.push_event_sync(AssetEvent::Failed {
                            id: p.parent_id,
                            error: err,
                        });
                    }
                    PendingCompletion::Reload => {
                        self.push_event_sync(AssetEvent::ReloadFailed {
                            id: p.parent_id,
                            error: err,
                        });
                    }
                }
                false
            } else {
                true
            }
        });
    }

    fn begin_pending_load(&self, pending: PendingLoad) {
        for &dep_id in &pending.dep_ids {
            if let Err(err) = self.load_dependency(dep_id) {
                let err = Arc::new(err);
                self.fail_pending_load(pending, err);
                return;
            }
        }
        let mut completions = self
            .pending_completions
            .lock()
            .expect("pending_completions lock poisoned");
        completions.push(pending);
    }

    fn complete_pending_load(&self, pending: PendingLoad) {
        match pending.completion {
            PendingCompletion::Load => {
                pending
                    .parent_handle
                    .erased_set_loaded(pending.decoded_data);
                self.push_event_sync(AssetEvent::Loaded {
                    id: pending.parent_id,
                    type_id: pending.asset_type_id,
                });
            }
            PendingCompletion::Reload => {
                if pending
                    .parent_handle
                    .erased_reload_with(pending.decoded_data)
                {
                    self.push_event_sync(AssetEvent::Reloaded {
                        id: pending.parent_id,
                    });
                } else {
                    let err = Arc::new(AssetError::TypeMismatch {
                        id: pending.parent_id,
                        requested: format!("{:?}", pending.asset_type_id),
                        actual: pending.parent_handle.asset_type_name().to_string(),
                    });
                    self.push_event_sync(AssetEvent::ReloadFailed {
                        id: pending.parent_id,
                        error: err,
                    });
                }
            }
        }
    }

    fn fail_pending_load(&self, pending: PendingLoad, err: Arc<AssetError>) {
        if pending.completion == PendingCompletion::Load {
            pending.parent_handle.erased_set_failed(Arc::clone(&err));
            self.push_event_sync(AssetEvent::Failed {
                id: pending.parent_id,
                error: err,
            });
        } else {
            self.push_event_sync(AssetEvent::ReloadFailed {
                id: pending.parent_id,
                error: err,
            });
        }
    }

    /// Start loading a dependency by its `AssetId`, using the dependency's
    /// catalog type metadata to find the appropriate registered loader.
    /// If the asset is already tracked with the same type, this is a no-op.
    fn load_dependency(&self, id: AssetId) -> Result<(), AssetError> {
        let entry = self
            .catalogs
            .resolve_id(id)
            .ok_or_else(|| AssetError::NotFound(format!("no catalog entry for dependency {id}")))?;

        let starter = self.dependency_starter_for(entry)?;

        if let Some(existing) = self.handles.get(&id) {
            if existing.value().asset_type_id() == starter.rust_type_id {
                if existing.value().state() == crate::handle::HandleState::Missing {
                    return Err(AssetError::NotFound(format!("dependency {id} is missing")));
                }
                return Ok(());
            }
            return Err(AssetError::TypeMismatch {
                id,
                requested: entry.type_name.clone(),
                actual: self
                    .load_records
                    .get(&id)
                    .map(|record| record.display_type_name())
                    .unwrap_or_else(|| existing.value().asset_type_name().to_string()),
            });
        }

        (starter.start)(self, id)
    }

    fn dependency_starter_for(
        &self,
        entry: &crate::catalog::CatalogEntry,
    ) -> Result<DependencyStarter, AssetError> {
        let type_name = entry.type_name.trim();
        if !type_name.is_empty() {
            if let Some(&starter) = self.dep_starters.get(type_name) {
                return Ok(starter);
            }
            return Err(AssetError::NoLoader(format!(
                "no loader registered for dependency {} with catalog type {}",
                entry.asset_id, type_name
            )));
        }

        if let Some(ext) = catalog_entry_extension(entry) {
            if let Some(&starter) = self.extension_dep_starters.get(&ext) {
                return Ok(starter);
            }
        }

        Err(AssetError::NoLoader(format!(
            "no loader registered for dependency {} with catalog type {}",
            entry.asset_id, entry.type_name
        )))
    }

    fn find_provider(&self, group: &GroupDescriptor) -> Option<Arc<dyn AssetProvider>> {
        self.providers.iter().find(|p| p.can_serve(group)).cloned()
    }

    /// Transition a handle to `HandleState::Missing`.
    ///
    /// Called when the source file for an asset is deleted. If the handle
    /// exists and was in a `Loaded` state, we first swap it from `Loaded`
    /// back to `Loading` (via the atomic CAS), then store `Missing`. If
    /// the handle was in any other non-loaded state, `set_missing` already
    /// handles it.
    pub fn mark_missing(&self, asset_id: AssetId) {
        if let Some(entry) = self.handles.get(&asset_id) {
            let handle = entry.value();
            // erased_set_missing transitions from any state to Missing.
            handle.erased_set_missing();
            self.push_event_sync(AssetEvent::Removed { id: asset_id });
        }
    }

    /// Release a tracked asset: drop its CPU-side entry and emit the `Removed`
    /// event downstream caches (e.g. the GPU mesh cache) evict on. Returns
    /// `true` if an entry was present and removed, `false` if the id was already
    /// gone.
    ///
    /// Unlike [`mark_missing`](Self::mark_missing), which keeps the handle alive
    /// in a `Missing` state for hot-reload, this fully forgets the asset so a
    /// later lookup or reload sees an unregistered id. It backs the
    /// script-facing `Mesh.Release` path: geometry created from script data has
    /// no source file to reload from, so the entry should disappear outright.
    pub fn release(&self, asset_id: AssetId) -> bool {
        let removed = self.handles.remove(&asset_id).is_some();
        if removed {
            self.load_records.remove(&asset_id);
            self.priorities.remove(&asset_id);
            self.push_event_sync(AssetEvent::Removed { id: asset_id });
        }
        removed
    }

    /// Queue a hot-reload request. The hot_reload_system will process it.
    pub fn request_reload(&self, asset_id: AssetId, new_bytes: Vec<u8>) {
        let mut reloads = self.reload_requests.lock().expect("reload lock poisoned");
        reloads.push(crate::hot_reload::HotReloadRequest {
            asset_id,
            new_bytes,
        });
    }

    /// Drain pending reload requests (called by hot_reload_system).
    pub fn drain_reload_requests(&self) -> Vec<crate::hot_reload::HotReloadRequest> {
        let mut reloads = self.reload_requests.lock().expect("reload lock poisoned");
        drain_vec_preserving_capacity(&mut reloads)
    }

    /// Set the eviction priority for an asset.
    pub fn set_priority(&self, id: AssetId, tier: PriorityTier) {
        self.priorities.insert(id, tier);
    }

    /// Get the eviction priority for an asset. Returns `Normal` if not set.
    pub fn priority(&self, id: AssetId) -> PriorityTier {
        self.priorities
            .get(&id)
            .map(|r| *r)
            .unwrap_or(PriorityTier::Normal)
    }

    /// Scan all handles and move zero-ref-count assets to the eviction pool.
    /// Assets that were re-referenced are removed from the pool.
    /// Called each frame by the ref_count_cleanup_system.
    pub fn update_eviction_pool(&self) {
        let mut pool = self
            .eviction_pool
            .lock()
            .expect("eviction_pool lock poisoned");

        for entry in self.handles.iter() {
            let id = *entry.key();
            let handle = entry.value();
            let ref_count = handle.ref_count();

            if ref_count == 0
                && handle.state() == crate::handle::HandleState::Loaded
                && !pool.contains(id)
            {
                let size = self
                    .catalogs
                    .resolve_id(id)
                    .map(|e| e.uncompressed_size)
                    .unwrap_or(0);
                let priority = self.priority_for_eviction(id);
                pool.insert(id, size, priority);
            } else if ref_count > 0 && pool.contains(id) {
                pool.remove(id);
            }
        }
    }

    /// Run eviction against the unreferenced pool budget. Returns evicted IDs.
    pub fn run_eviction(&self, unreferenced_pool_budget_bytes: u64) -> Vec<AssetId> {
        let mut pool = self
            .eviction_pool
            .lock()
            .expect("eviction_pool lock poisoned");
        let evicted = pool.evict_to_budget(unreferenced_pool_budget_bytes);

        for &id in &evicted {
            self.handles.remove(&id);
            self.load_records.remove(&id);
            self.priorities.remove(&id);
            self.push_event_sync(AssetEvent::Unloaded { id });
        }

        evicted
    }

    /// Total bytes in the unreferenced eviction pool.
    pub fn eviction_pool_bytes(&self) -> u64 {
        let pool = self
            .eviction_pool
            .lock()
            .expect("eviction_pool lock poisoned");
        pool.total_bytes()
    }

    fn priority_for_eviction(&self, id: AssetId) -> PriorityTier {
        // Check explicit override first.
        if let Some(tier) = self.priorities.get(&id) {
            return *tier;
        }
        // Check if the content group is always_loaded -> Critical.
        if let Some(entry) = self.catalogs.resolve_id(id) {
            if let Some(group) = self.catalogs.group_descriptor(entry.content_group) {
                if group.always_loaded {
                    return PriorityTier::Critical;
                }
            }
        }
        PriorityTier::Normal
    }

    /// Load all assets matching a catalog label. Returns a `GroupHandle`
    /// that tracks the progress of the entire batch.
    pub fn load_label(&self, label: &str) -> GroupHandle {
        let entries = self.catalogs.resolve_label(label);
        let mut handles: Vec<(AssetId, UntypedHandle)> = Vec::new();
        for entry in entries {
            self.append_group_handle_for_entry(entry, &mut handles);
        }
        GroupHandle::new(handles)
    }

    /// Load all assets in a content group by group ID.
    pub fn load_group(&self, group_id: GroupId) -> GroupHandle {
        let all = self.catalogs.all_entries();
        let mut handles: Vec<(AssetId, UntypedHandle)> = Vec::new();
        for entry in all
            .into_iter()
            .filter(|entry| entry.content_group == group_id)
        {
            self.append_group_handle_for_entry(entry, &mut handles);
        }
        GroupHandle::new(handles)
    }

    /// Preload all assets matching a catalog label. Same as `load_label`
    /// but also sets `Critical` priority to prevent eviction.
    pub fn preload(&self, label: &str) -> GroupHandle {
        let group = self.load_label(label);
        for id in group.asset_ids() {
            self.set_priority(id, PriorityTier::Critical);
        }
        group
    }

    /// Load an asset by key string in a type-erased manner. Uses the extension
    /// from the catalog entry's key to find the appropriate loader via
    /// `dep_starters`.
    pub fn load_by_key_untyped(&self, key: &str) -> Result<UntypedHandle, AssetError> {
        let entry = self
            .resolve_catalog_key(key)
            .ok_or_else(|| AssetError::NotFound(format!("key not found: {key}")))?;
        let id = entry.asset_id;

        if let Some(existing) = self.handles.get(&id) {
            let starter = self.dependency_starter_for(entry)?;
            if existing.value().asset_type_id() != starter.rust_type_id {
                return Err(AssetError::TypeMismatch {
                    id,
                    requested: entry.type_name.clone(),
                    actual: self
                        .load_records
                        .get(&id)
                        .map(|record| record.display_type_name())
                        .unwrap_or_else(|| existing.value().asset_type_name().to_string()),
                });
            }
            if existing.value().state() == crate::handle::HandleState::Missing {
                return Err(AssetError::NotFound(format!("asset {id} is missing")));
            }
            return Ok(existing.value().clone());
        }

        self.load_dependency(id)?;

        self.handles
            .get(&id)
            .map(|h| h.value().clone())
            .ok_or_else(|| AssetError::NoLoader(format!("no loader for key: {key}")))
    }

    /// Load an asset by ID in a type-erased manner. Uses the catalog entry's
    /// type metadata or key extension to select the registered loader.
    pub fn load_by_id_untyped(&self, id: AssetId) -> Result<UntypedHandle, AssetError> {
        let entry = self
            .catalogs
            .resolve_id(id)
            .ok_or_else(|| AssetError::NotFound(format!("asset id not found: {id}")))?;

        if let Some(existing) = self.handles.get(&id) {
            let starter = self.dependency_starter_for(entry)?;
            if existing.value().asset_type_id() != starter.rust_type_id {
                return Err(AssetError::TypeMismatch {
                    id,
                    requested: entry.type_name.clone(),
                    actual: self
                        .load_records
                        .get(&id)
                        .map(|record| record.display_type_name())
                        .unwrap_or_else(|| existing.value().asset_type_name().to_string()),
                });
            }
            if existing.value().state() == crate::handle::HandleState::Missing {
                return Err(AssetError::NotFound(format!("asset {id} is missing")));
            }
            return Ok(existing.value().clone());
        }

        self.load_dependency(id)?;

        self.handles
            .get(&id)
            .map(|h| h.value().clone())
            .ok_or_else(|| AssetError::NoLoader(format!("no loader for asset id: {id}")))
    }

    /// Get an untyped handle for an asset by its ID, if one exists.
    pub fn get_untyped_handle(&self, id: AssetId) -> Option<UntypedHandle> {
        self.handles.get(&id).map(|h| h.value().clone())
    }

    /// Release all cached handles matching a catalog label.
    ///
    /// For each matching asset that is currently cached and not still loading:
    /// - Removes the server's internal handle reference
    /// - Inserts the asset into the LRU eviction pool (if `Loaded`)
    ///
    /// Handles held by external code (C#, systems) remain valid. The assets
    /// become eviction candidates. In-flight loads (state `Loading`) are not
    /// affected and will complete normally.
    ///
    /// Returns the number of assets unloaded.
    pub fn unload_label(&self, label: &str) -> usize {
        let entries = self.catalogs.resolve_label(label);
        let mut count = 0;

        for entry in entries {
            let id = entry.asset_id;

            let handle = match self.handles.get(&id) {
                Some(h) => h.value().clone(),
                None => continue,
            };

            // Skip assets that are still loading -- let them complete normally.
            if handle.state() == crate::handle::HandleState::Loading {
                continue;
            }

            // Remove from the server's handle map.
            self.handles.remove(&id);
            self.load_records.remove(&id);

            // If the asset was loaded, insert into the eviction pool so it
            // becomes an eviction candidate.
            if handle.state() == crate::handle::HandleState::Loaded {
                let size = self
                    .catalogs
                    .resolve_id(id)
                    .map(|e| e.uncompressed_size)
                    .unwrap_or(0);
                let priority = self.priority_for_eviction(id);
                let mut pool = self
                    .eviction_pool
                    .lock()
                    .expect("eviction_pool lock poisoned");
                pool.insert(id, size, priority);
            }

            count += 1;
        }

        count
    }
}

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

fn registered_type_names<T: Asset>() -> Vec<String> {
    let full = std::any::type_name::<T>();
    let short = full.rsplit("::").next().unwrap_or(full);
    let mut names = vec![short.to_string()];
    if short != full {
        names.push(full.to_string());
    }
    names.extend(
        catalog_type_names_for_runtime_type(short)
            .iter()
            .map(|name| (*name).to_string()),
    );
    names.sort();
    names.dedup();
    names
}

fn catalog_type_names_for_runtime_type(short_type_name: &str) -> &'static [&'static str] {
    match short_type_name {
        "Image" => &["Texture"],
        "NodeAsset" => &["Node"],
        // Materials use the namespaced type strings emitted by importers reading
        // the `.acaciadata` envelope's `type = "..."` header.
        "UnlitMaterial" => &["acacia.material.unlit"],
        "PbrMaterial" => &["acacia.material.pbr"],
        "StylizedMaterial" => &["acacia.material.stylized"],
        // Authored particle effects use the namespaced type string emitted by
        // the importer reading the `.acaciadata` envelope's `type = "..."`
        // header.
        "ParticleEffect" => &["acacia.particles.ParticleEffect"],
        _ => &[],
    }
}

fn catalog_entry_extension(entry: &crate::catalog::CatalogEntry) -> Option<String> {
    entry.keys.iter().find_map(|key| {
        if let Some(extension) = key
            .split_once('#')
            .and_then(|(_, fragment)| fragment.rsplit_once('.').map(|(_, extension)| extension))
            .filter(|extension| !extension.is_empty())
        {
            return Some(extension.to_string());
        }
        let path = key.split_once('#').map(|(path, _)| path).unwrap_or(key);
        path.rsplit_once('.')
            .map(|(_, extension)| extension)
            .filter(|extension| !extension.is_empty())
            .map(str::to_string)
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
mod tests {
    use super::*;
    use crate::catalog::TomlCatalog;
    use crate::handle::HandleState;
    use crate::loader::LoadContext;
    use crate::provider::MemoryProvider;

    struct TextAsset {
        content: String,
    }
    impl acacia_core::Resource for TextAsset {}
    impl Asset for TextAsset {}

    struct OtherAsset;
    impl acacia_core::Resource for OtherAsset {}
    impl Asset for OtherAsset {}

    struct Image;
    impl acacia_core::Resource for Image {}
    impl Asset for Image {}

    struct TextLoader;
    impl AssetLoader for TextLoader {
        type Asset = TextAsset;
        fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
            let content = String::from_utf8(bytes.to_vec())
                .map_err(|e| AssetError::Deserialize(e.to_string()))?;
            Ok(TextAsset { content })
        }
        fn extensions(&self) -> &[&str] {
            &["txt"]
        }
    }

    struct OtherLoader;
    impl AssetLoader for OtherLoader {
        type Asset = OtherAsset;
        fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<OtherAsset, AssetError> {
            Ok(OtherAsset)
        }
        fn extensions(&self) -> &[&str] {
            &["other"]
        }
    }

    struct ExtALoader;
    impl AssetLoader for ExtALoader {
        type Asset = TextAsset;
        fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
            let content = String::from_utf8(bytes.to_vec())
                .map_err(|e| AssetError::Deserialize(e.to_string()))?;
            Ok(TextAsset {
                content: format!("a:{content}"),
            })
        }
        fn extensions(&self) -> &[&str] {
            &["a"]
        }
    }

    struct ExtBLoader;
    impl AssetLoader for ExtBLoader {
        type Asset = TextAsset;
        fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
            let content = String::from_utf8(bytes.to_vec())
                .map_err(|e| AssetError::Deserialize(e.to_string()))?;
            Ok(TextAsset {
                content: format!("b:{content}"),
            })
        }
        fn extensions(&self) -> &[&str] {
            &["b"]
        }
    }

    #[test]
    fn register_loader_and_load_from_bytes() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let id = AssetId::new();
        let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "hello");
    }

    #[test]
    fn load_from_bytes_emits_loaded_event() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let id = AssetId::new();
        server.load_from_bytes::<TextAsset>(id, b"hello");

        let events = server.drain_events();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], AssetEvent::Loaded { id: eid, .. } if *eid == id));
    }

    #[test]
    fn load_coalescing_same_id_returns_same_handle() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let id = AssetId::new();
        let h1 = server.load_from_bytes::<TextAsset>(id, b"first");
        let h2 = server.load_from_bytes::<TextAsset>(id, b"second");

        assert_eq!(h1.id(), h2.id());
        assert_eq!(h1.get().unwrap().content, "first");
    }

    #[test]
    fn load_same_id_as_other_type_fails_without_overwriting_canonical_handle() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(OtherLoader);

        let id = AssetId::new();
        let original = server.load_from_bytes::<TextAsset>(id, b"text");
        let wrong_type = server.load_from_bytes::<OtherAsset>(id, b"other");

        assert_eq!(original.state(), HandleState::Loaded);
        assert_eq!(original.get().unwrap().content, "text");
        assert_eq!(wrong_type.state(), HandleState::Failed);
        assert!(matches!(
            wrong_type.error().as_deref(),
            Some(AssetError::TypeMismatch {
                id: error_id,
                requested,
                ..
            }) if *error_id == id && requested == "OtherAsset"
        ));

        let canonical = server
            .get_handle::<TextAsset>(id)
            .expect("original typed handle should remain canonical");
        assert_eq!(canonical.get().unwrap().content, "text");
        assert!(server.get_handle::<OtherAsset>(id).is_none());

        let events = server.drain_events();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, AssetEvent::Loaded { id: event_id, .. } if *event_id == id))
                .count(),
            1
        );
        assert!(events.iter().any(
            |event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)
        ));
    }

    #[test]
    fn load_rejects_catalog_type_mismatch_without_inserting_handle() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["asset.other"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);

        let handle = server.load::<TextAsset>(id);

        assert_eq!(handle.state(), HandleState::Failed);
        assert!(matches!(
            handle.error().as_deref(),
            Some(AssetError::TypeMismatch {
                id: error_id,
                requested,
                actual,
            }) if *error_id == id && requested == "TextAsset" && actual == "OtherAsset"
        ));
        assert!(server.get_untyped_handle(id).is_none());
    }

    #[test]
    fn has_catalog_entry_reports_catalog_membership_without_loading() {
        let id = AssetId::new();
        let missing = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["asset.txt"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.add_catalog(catalog);

        assert!(server.has_catalog_entry(id));
        assert!(!server.has_catalog_entry(missing));
        assert!(server.get_untyped_handle(id).is_none());
    }

    #[test]
    fn registered_type_names_include_runtime_catalog_keys() {
        let names = registered_type_names::<Image>();
        assert!(names.iter().any(|name| name == "Image"));
        assert!(names.iter().any(|name| name == "Texture"));
    }

    #[test]
    fn catalog_type_names_include_particle_effect_catalog_key() {
        // Authored particle effects resolve via the namespaced type string the
        // importer writes into the `.acaciadata` envelope.
        assert_eq!(
            catalog_type_names_for_runtime_type("ParticleEffect"),
            &["acacia.particles.ParticleEffect"]
        );
    }

    #[test]
    fn same_asset_type_loaders_are_selected_by_extension() {
        let a_id = AssetId::new();
        let b_id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{a_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["first.a"]

[[entries]]
asset_id = "{b_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["second.b"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(a_id, b"one".to_vec());
        provider.insert(b_id, b"two".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(ExtALoader);
        server.register_loader(ExtBLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let a = server.load::<TextAsset>(a_id);
        let b = server.load::<TextAsset>(b_id);

        let start = std::time::Instant::now();
        while a.state() != HandleState::Loaded || b.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("extension-selected loads timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(a.get().unwrap().content, "a:one");
        assert_eq!(b.get().unwrap().content, "b:two");
    }

    #[test]
    fn same_asset_type_loader_rejects_unknown_catalog_extension() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["unknown.c"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(ExtALoader);
        server.register_loader(ExtBLoader);
        server.add_catalog(catalog);

        let handle = server.load_from_bytes::<TextAsset>(id, b"bad");

        assert_eq!(handle.state(), HandleState::Failed);
        assert!(matches!(
            handle.error().as_deref(),
            Some(AssetError::NoLoader(_))
        ));
    }

    #[test]
    fn duplicate_loader_registration_keeps_single_loader_extension_fallback() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["source.png#sprite/idle_down"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(TextLoader);
        server.add_catalog(catalog);

        let handle = server.load_from_bytes::<TextAsset>(id, b"hello");

        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "hello");
    }

    #[test]
    fn reload_uses_original_extension_loader_for_same_asset_type() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["sound.b"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(ExtALoader);
        server.register_loader(ExtBLoader);
        server.add_catalog(catalog);

        let handle = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(handle.get().unwrap().content, "b:old");

        server.perform_reload(id, b"new").unwrap();
        assert_eq!(handle.get().unwrap().content, "b:new");
    }

    #[test]
    fn reload_uses_current_catalog_extension_after_catalog_override() {
        let id = AssetId::new();
        let base_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.a"]
"#,
        ))
        .unwrap();
        let override_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.b"]
"#,
        ))
        .unwrap();

        let mut server = AssetServer::new();
        server.register_loader(ExtALoader);
        server.register_loader(ExtBLoader);
        server.add_catalog(base_catalog);

        let handle = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(handle.get().unwrap().content, "a:old");

        server.add_catalog(override_catalog);
        server.perform_reload(id, b"new").unwrap();
        assert_eq!(handle.get().unwrap().content, "b:new");
    }

    #[test]
    fn reload_rejects_catalog_override_type_mismatch() {
        let id = AssetId::new();
        let base_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.txt"]
"#,
        ))
        .unwrap();
        let override_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.txt"]
"#,
        ))
        .unwrap();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(OtherLoader);
        server.add_catalog(base_catalog);

        let handle = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(handle.get().unwrap().content, "old");
        server.drain_events();

        server.add_catalog(override_catalog);
        let result = server.perform_reload(id, b"new");

        assert!(matches!(
            result,
            Err(AssetError::TypeMismatch {
                id: error_id,
                requested,
                actual,
            }) if error_id == id && requested == "TextAsset" && actual == "OtherAsset"
        ));
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "old");
        let events = server.drain_events();
        assert!(events.iter().all(
            |event| !matches!(event, AssetEvent::Reloaded { id: event_id } if *event_id == id)
        ));
        assert!(events.iter().any(
            |event| matches!(event, AssetEvent::ReloadFailed { id: event_id, .. } if *event_id == id)
        ));
    }

    #[test]
    fn load_from_bytes_no_loader_fails() {
        let server = AssetServer::new();
        let id = AssetId::new();
        let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
        assert_eq!(handle.state(), HandleState::Failed);
    }

    #[test]
    fn async_load_completes() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["test.txt"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"async".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load::<TextAsset>(id);

        // Wait for async completion (poll with timeout)
        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("async load timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.get().unwrap().content, "async");
    }

    #[test]
    fn async_load_failure() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        // No data in MemoryProvider -> will fail
        let provider = MemoryProvider::new();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load::<TextAsset>(id);

        let start = std::time::Instant::now();
        while handle.state() == HandleState::Loading {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("async load timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.state(), HandleState::Failed);
    }

    #[test]
    fn async_coalescing() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 4
uncompressed_size = 4
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"data".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let h1 = server.load::<TextAsset>(id);
        let h2 = server.load::<TextAsset>(id);
        assert_eq!(h1.id(), h2.id());
    }

    #[test]
    fn drain_events_includes_async() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 2
uncompressed_size = 2
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"ok".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load::<TextAsset>(id);

        // Wait for completion
        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        let events = server.drain_events();
        assert!(!events.is_empty());
        assert!(events
            .iter()
            .any(|e| matches!(e, AssetEvent::Loaded { id: eid, .. } if *eid == id)));
    }

    #[test]
    fn multiple_concurrent_loads() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id1, b"a".to_vec());
        provider.insert(id2, b"b".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let h1 = server.load::<TextAsset>(id1);
        let h2 = server.load::<TextAsset>(id2);

        let start = std::time::Instant::now();
        loop {
            if h1.state() == HandleState::Loaded && h2.state() == HandleState::Loaded {
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(h1.get().unwrap().content, "a");
        assert_eq!(h2.get().unwrap().content, "b");
    }

    #[test]
    fn load_key_resolves_through_catalog() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["test.txt"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load_key::<TextAsset>("test.txt").unwrap();

        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.get().unwrap().content, "hello");
    }

    #[test]
    fn load_key_accepts_project_assets_uri_for_relative_catalog_key() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["ui/chrome/title-background.png"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server
            .load_key::<TextAsset>("project://assets/ui/chrome/title-background.png")
            .unwrap();

        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.get().unwrap().content, "hello");
    }

    #[test]
    fn load_key_resolves_all_forms_for_assets_prefixed_catalog_key() {
        // The catalog entry's stored key carries the canonical `assets/` prefix
        // (exactly what the registry writes). All three query forms must
        // resolve to it: verbatim, the canonical `project://assets/...` URI, and
        // the bare project-relative form.
        for query in [
            "assets/ui/crosshair.png",
            "project://assets/ui/crosshair.png",
            "ui/crosshair.png",
        ] {
            let id = AssetId::new();
            let toml_str = format!(
                r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["assets/ui/crosshair.png"]
"#,
            );

            let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
            let mut provider = MemoryProvider::new();
            provider.insert(id, b"hello".to_vec());

            let mut server = AssetServer::new();
            server.register_loader(TextLoader);
            server.add_catalog(catalog);
            server.add_provider(provider);

            let handle = server
                .load_key::<TextAsset>(query)
                .unwrap_or_else(|err| panic!("query {query:?} failed to resolve: {err:?}"));

            let start = std::time::Instant::now();
            while handle.state() != HandleState::Loaded {
                if start.elapsed() > std::time::Duration::from_secs(5) {
                    panic!("query {query:?} timed out");
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }

            assert_eq!(
                handle.get().unwrap().content,
                "hello",
                "query {query:?} resolved to the wrong entry"
            );
        }
    }

    #[test]
    fn load_by_key_untyped_accepts_project_assets_uri_for_relative_catalog_key() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["ui/chrome/title-background.png"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server
            .load_by_key_untyped("project://assets/ui/chrome/title-background.png")
            .unwrap();

        assert_eq!(handle.id(), id);
    }

    #[test]
    fn load_missing_catalog_entry_fails() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let handle = server.load::<TextAsset>(AssetId::new());
        assert_eq!(handle.state(), HandleState::Failed);
    }

    #[test]
    fn get_handle_returns_existing() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let id = AssetId::new();
        server.load_from_bytes::<TextAsset>(id, b"hi");

        let handle = server.get_handle::<TextAsset>(id).expect("should exist");
        assert_eq!(handle.id(), id);
    }

    #[test]
    fn get_handle_returns_none_for_unknown() {
        let server = AssetServer::new();
        assert!(server.get_handle::<TextAsset>(AssetId::new()).is_none());
    }

    #[test]
    fn entry_ids_matching_filters_catalog_entries_without_entry_clones() {
        let text_id = AssetId::new();
        let image_id = AssetId::new();
        let override_id = AssetId::new();
        let catalog_a = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "group-a.bin"
compression = "none"

[[entries]]
asset_id = "{text_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["text/a.txt"]
labels = ["startup"]

[[entries]]
asset_id = "{image_id}"
type_name = "Image"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["image/a.png"]
labels = ["startup"]

[[entries]]
asset_id = "{override_id}"
type_name = "TextAsset"
content_group = 1
offset = 2
compressed_size = 1
uncompressed_size = 1
keys = ["text/old.txt"]
labels = ["startup"]
"#,
        ))
        .unwrap();
        let catalog_b = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 2
file = "group-b.bin"
compression = "none"

[[entries]]
asset_id = "{override_id}"
type_name = "Image"
content_group = 2
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["image/override.png"]
labels = ["startup"]
"#,
        ))
        .unwrap();

        let mut server = AssetServer::new();
        server.add_catalog(catalog_a);
        server.add_catalog(catalog_b);

        let ids = server.entry_ids_matching(|entry| entry.type_name == "TextAsset");

        assert_eq!(ids, vec![text_id]);
    }

    #[test]
    fn load_key_missing_key_returns_error() {
        let server = AssetServer::new();
        let result = server.load_key::<TextAsset>("nonexistent");
        assert!(result.is_err());
    }

    #[test]
    fn failed_load_emits_failed_event() {
        let server = AssetServer::new();
        server.load_from_bytes::<TextAsset>(AssetId::new(), b"data");
        let events = server.drain_events();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], AssetEvent::Failed { .. }));
    }

    #[test]
    fn drain_events_clears_queue() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.load_from_bytes::<TextAsset>(AssetId::new(), b"a");
        server.load_from_bytes::<TextAsset>(AssetId::new(), b"b");

        let events = server.drain_events();
        assert_eq!(events.len(), 2);

        let events = server.drain_events();
        assert!(events.is_empty());
    }

    #[test]
    fn drain_events_preserves_pending_queue_capacity() {
        let server = AssetServer::new();
        {
            let mut events = server.pending_events.lock().unwrap();
            events.reserve(8);
        }
        let capacity = server.pending_events.lock().unwrap().capacity();

        server.push_event_sync(AssetEvent::Removed { id: AssetId::new() });
        let events = server.drain_events();

        assert_eq!(events.len(), 1);
        let pending = server.pending_events.lock().unwrap();
        assert!(pending.is_empty());
        assert_eq!(pending.capacity(), capacity);
    }

    #[test]
    fn drain_reload_requests_preserves_queue_capacity() {
        let server = AssetServer::new();
        {
            let mut reloads = server.reload_requests.lock().unwrap();
            reloads.reserve(8);
        }
        let capacity = server.reload_requests.lock().unwrap().capacity();

        server.request_reload(AssetId::new(), b"new".to_vec());
        let reloads = server.drain_reload_requests();

        assert_eq!(reloads.len(), 1);
        let pending = server.reload_requests.lock().unwrap();
        assert!(pending.is_empty());
        assert_eq!(pending.capacity(), capacity);
    }

    #[test]
    fn pending_dependency_cycle_ids_finds_only_pending_cycles() {
        let a = AssetId::new();
        let b = AssetId::new();
        let c = AssetId::new();
        let outside = AssetId::new();

        let b_deps = [c];
        let c_deps = [b];
        let outside_deps = [a];
        let cycles = pending_dependency_cycle_ids([
            (a, &[][..]),
            (b, &b_deps[..]),
            (c, &c_deps[..]),
            (outside, &outside_deps[..]),
        ]);

        assert!(!cycles.contains(&a));
        assert!(cycles.contains(&b));
        assert!(cycles.contains(&c));
        assert!(!cycles.contains(&outside));
    }

    #[test]
    fn pending_dependency_cycle_ids_ignores_non_pending_dependencies() {
        let a = AssetId::new();
        let external = AssetId::new();
        let deps = [external];

        let cycles = pending_dependency_cycle_ids([(a, &deps[..])]);

        assert!(cycles.is_empty());
    }

    #[test]
    fn id_to_path_resolves_through_catalog() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["textures/hero.png"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.add_catalog(catalog);

        assert_eq!(server.id_to_path(id), Some("textures/hero.png".to_string()));
    }

    #[test]
    fn type_name_for_id_resolves_through_catalog() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["data/hero.txt"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.add_catalog(catalog);

        assert_eq!(server.type_name_for_id(id), Some("TextAsset".to_string()));
    }

    #[test]
    fn id_to_path_returns_none_for_unknown() {
        let server = AssetServer::new();
        assert_eq!(server.id_to_path(AssetId::new()), None);
    }

    #[test]
    fn catalog_dependency_queries_use_entry_metadata() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 6
uncompressed_size = 6
keys = ["parent.txt"]
dependencies = ["{child_id}", "{child_id}"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["child.txt"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.add_catalog(catalog);

        assert_eq!(server.dependencies_of(parent_id), vec![child_id]);
        assert_eq!(server.dependents_of(child_id), vec![parent_id]);
    }

    // -----------------------------------------------------------------------
    // Dependency loading tests
    // -----------------------------------------------------------------------

    /// A loader that records dependencies listed in the byte content.
    /// Format: "content|dep_id1,dep_id2,..."
    struct DepTextLoader;
    impl AssetLoader for DepTextLoader {
        type Asset = TextAsset;
        fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
            let s = String::from_utf8(bytes.to_vec())
                .map_err(|e| AssetError::Deserialize(e.to_string()))?;
            if let Some((content, deps_str)) = s.split_once('|') {
                for dep in deps_str.split(',').filter(|s| !s.is_empty()) {
                    let dep_id: AssetId = dep
                        .parse()
                        .map_err(|e| AssetError::Deserialize(format!("{e:?}")))?;
                    ctx.add_dependency(dep_id);
                }
                Ok(TextAsset {
                    content: content.to_string(),
                })
            } else {
                Ok(TextAsset { content: s })
            }
        }
        fn extensions(&self) -> &[&str] {
            &["txt"]
        }
    }

    fn make_dep_catalog(entries: &[(AssetId, &str, &[AssetId])]) -> (String, MemoryProvider) {
        let mut toml =
            String::from("[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n");
        let mut provider = MemoryProvider::new();
        for (id, content, deps) in entries {
            let deps_toml: Vec<String> = deps.iter().map(|d| format!("\"{d}\"")).collect();
            let dep_str: String = deps
                .iter()
                .map(|d| d.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let data = if deps.is_empty() {
                content.to_string()
            } else {
                format!("{content}|{dep_str}")
            };
            let data_bytes = data.as_bytes();
            toml.push_str(&format!(
                "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"TextAsset\"\ncontent_group = 1\noffset = 0\ncompressed_size = {}\nuncompressed_size = {}\nkeys = [\"{id}.txt\"]\ndependencies = [{}]\n\n",
                data_bytes.len(),
                data_bytes.len(),
                deps_toml.join(", "),
            ));
            provider.insert(*id, data_bytes.to_vec());
        }
        (toml, provider)
    }

    #[test]
    fn sync_load_from_bytes_with_dependency_waits_for_dependency() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let (toml_str, provider) =
            make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let bytes = format!("parent|{child_id}");
        let handle = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());

        assert_eq!(
            handle.state(),
            HandleState::Loading,
            "parent must stay Loading until its dependency is loaded"
        );

        let start = std::time::Instant::now();
        while handle.state() == HandleState::Loading {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for sync dependency resolution");
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "parent");
        let child = server
            .get_handle::<TextAsset>(child_id)
            .expect("child should have been auto-started");
        assert_eq!(child.state(), HandleState::Loaded);
        assert_eq!(child.get().unwrap().content, "child");
    }

    #[test]
    fn reload_with_new_loader_dependency_completes_after_dependency_loads() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let (toml_str, provider) =
            make_dep_catalog(&[(parent_id, "parent", &[]), (child_id, "child", &[])]);

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load_from_bytes::<TextAsset>(parent_id, b"old");
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "old");

        let bytes = format!("new|{child_id}");
        server.perform_reload(parent_id, bytes.as_bytes()).unwrap();
        assert_eq!(
            handle.get().unwrap().content,
            "old",
            "old asset should remain live until reload dependencies finish"
        );

        let start = std::time::Instant::now();
        while handle.get().unwrap().content != "new" {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for pending reload dependency resolution");
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.state(), HandleState::Loaded);
        assert!(server
            .drain_events()
            .iter()
            .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == parent_id)));
    }

    #[test]
    fn dependency_with_unregistered_catalog_type_fails_parent() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let parent_bytes = format!("parent|{child_id}");
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = {}
uncompressed_size = {}
keys = ["parent.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "UnknownDependencyAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["child.unknown"]
"#,
            parent_bytes.len(),
            parent_bytes.len(),
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);

        let handle = server.load_from_bytes::<TextAsset>(parent_id, parent_bytes.as_bytes());

        assert_eq!(handle.state(), HandleState::Failed);
        assert!(matches!(
            handle.error().as_deref(),
            Some(AssetError::NoLoader(_))
        ));
        assert!(server.get_untyped_handle(child_id).is_none());

        let events = server.drain_events();
        assert!(events
            .iter()
            .any(|event| matches!(event, AssetEvent::Failed { id, .. } if *id == parent_id)));
    }

    #[test]
    fn dependency_with_unregistered_type_does_not_fall_back_to_extension() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let parent_bytes = format!("parent|{child_id}");
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = {}
uncompressed_size = {}
keys = ["parent.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "UnknownDependencyAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["child.txt"]
"#,
            parent_bytes.len(),
            parent_bytes.len(),
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);

        let handle = server.load_from_bytes::<TextAsset>(parent_id, parent_bytes.as_bytes());

        assert_eq!(handle.state(), HandleState::Failed);
        assert!(matches!(
            handle.error().as_deref(),
            Some(AssetError::NoLoader(_))
        ));
        assert!(server.get_untyped_handle(child_id).is_none());
    }

    #[test]
    fn missing_dependency_fails_parent_instead_of_staying_pending() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let (toml_str, _provider) =
            make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);

        let child = server.load_from_bytes::<TextAsset>(child_id, b"child");
        assert_eq!(child.state(), HandleState::Loaded);
        server.mark_missing(child_id);
        server.drain_events();

        let bytes = format!("parent|{child_id}");
        let parent = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());

        assert_eq!(parent.state(), HandleState::Failed);
        assert!(matches!(
            parent.error().as_deref(),
            Some(AssetError::NotFound(_))
        ));
        assert!(server
            .drain_events()
            .iter()
            .any(|event| matches!(event, AssetEvent::Failed { id, .. } if *id == parent_id)));
    }

    #[test]
    fn dep_auto_load_simple() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let (toml_str, provider) =
            make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load::<TextAsset>(parent_id);

        // Parent stays Loading until deps resolve. Poll process_dependencies.
        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!(
                    "timed out, parent={:?}, child={:?}",
                    handle.state(),
                    server.get_handle::<TextAsset>(child_id).map(|h| h.state())
                );
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.get().unwrap().content, "parent");
        let child = server
            .get_handle::<TextAsset>(child_id)
            .expect("child should exist");
        assert_eq!(child.state(), HandleState::Loaded);
    }

    #[test]
    fn catalog_dependencies_delay_parent_until_loaded() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 6
uncompressed_size = 6
keys = ["project://assets/parent.txt"]
dependencies = ["{child_id}"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/child.txt#main"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(parent_id, b"parent".to_vec());
        provider.insert(child_id, b"child".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load::<TextAsset>(parent_id);

        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for catalog dependency");
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.get().unwrap().content, "parent");
        let child = server
            .get_handle::<TextAsset>(child_id)
            .expect("child should be auto-loaded from catalog dependency");
        assert_eq!(child.get().unwrap().content, "child");
    }

    #[test]
    fn dep_diamond() {
        //   A
        //  / \
        // B   C
        //  \ /
        //   D
        let a = AssetId::new();
        let b = AssetId::new();
        let c = AssetId::new();
        let d = AssetId::new();
        let (toml_str, provider) = make_dep_catalog(&[
            (a, "A", &[b, c]),
            (b, "B", &[d]),
            (c, "C", &[d]),
            (d, "D", &[]),
        ]);

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let ha = server.load::<TextAsset>(a);

        let start = std::time::Instant::now();
        while ha.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for diamond dep resolution");
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(ha.get().unwrap().content, "A");
        assert_eq!(
            server
                .get_handle::<TextAsset>(d)
                .unwrap()
                .get()
                .unwrap()
                .content,
            "D"
        );
    }

    #[test]
    fn dep_circular_detected_and_failed() {
        // A -> B -> A (circular)
        let a = AssetId::new();
        let b = AssetId::new();
        let (toml_str, provider) = make_dep_catalog(&[(a, "A", &[b]), (b, "B", &[a])]);

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let ha = server.load::<TextAsset>(a);

        // Both A and B depend on each other. Cycle detection should fail them.
        let start = std::time::Instant::now();
        while ha.state() == HandleState::Loading {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("circular dep caused hang");
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(ha.state(), HandleState::Failed);
    }

    #[test]
    fn dep_failure_cascades_to_parent() {
        let parent_id = AssetId::new();
        let child_id = AssetId::new();

        // Parent depends on child, but child has no data in provider -> fails.
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = {}
uncompressed_size = {}
keys = ["{parent_id}.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["{child_id}.txt"]
"#,
            format!("parent|{child_id}").len(),
            format!("parent|{child_id}").len(),
        );

        let mut provider = MemoryProvider::new();
        provider.insert(parent_id, format!("parent|{child_id}").into_bytes());
        // child_id intentionally NOT inserted -> fetch will fail

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let handle = server.load::<TextAsset>(parent_id);

        let start = std::time::Instant::now();
        while handle.state() == HandleState::Loading {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for failure cascade");
            }
            server.process_dependencies();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(handle.state(), HandleState::Failed);
    }

    #[test]
    fn reload_with_new_dependency_fails_without_emitting_reloaded() {
        let mut server = AssetServer::new();
        server.register_loader(DepTextLoader);

        let id = AssetId::new();
        let dep_id = AssetId::new();
        let handle = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "old");
        server.drain_events();

        let reload_bytes = format!("new|{dep_id}");
        let result = server.perform_reload(id, reload_bytes.as_bytes());

        assert!(matches!(result, Err(AssetError::NotFound(_))));
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "old");
        let events = server.drain_events();
        assert!(events.iter().all(
            |event| !matches!(event, AssetEvent::Reloaded { id: event_id } if *event_id == id)
        ));
        assert!(events.iter().any(
            |event| matches!(event, AssetEvent::ReloadFailed { id: event_id, .. } if *event_id == id)
        ));
    }

    // -----------------------------------------------------------------------
    // GroupHandle / load_label / load_group / preload tests
    // -----------------------------------------------------------------------

    #[test]
    fn load_label_returns_group_handle() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["a.txt"]
labels = ["level_1"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 5
keys = ["b.txt"]
labels = ["level_1"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id1, b"hello".to_vec());
        provider.insert(id2, b"world".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let group = server.load_label("level_1");
        assert_eq!(group.total_count(), 2);

        let ids = group.asset_ids();
        assert!(ids.contains(&id1));
        assert!(ids.contains(&id2));
    }

    #[test]
    fn load_label_includes_failed_handle_when_dependency_start_errors() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = ""
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["bad.unknown"]
labels = ["bad_label"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);

        let group = server.load_label("bad_label");

        assert_eq!(group.total_count(), 1);
        assert_eq!(group.asset_ids(), vec![id]);
        assert_eq!(group.failed_count(), 1);
        assert!(group.has_failed());
        assert!(server.get_untyped_handle(id).is_none());
        assert!(server.drain_events().iter().any(
            |event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)
        ));
    }

    #[test]
    fn load_group_includes_failed_handle_when_dependency_start_errors() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = ""
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["bad.unknown"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);

        let group = server.load_group(GroupId(1));

        assert_eq!(group.total_count(), 1);
        assert_eq!(group.asset_ids(), vec![id]);
        assert_eq!(group.failed_count(), 1);
        assert!(group.has_failed());
        assert!(server.drain_events().iter().any(
            |event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)
        ));
    }

    #[test]
    fn load_label_reports_failed_existing_handle_type_mismatch() {
        let id = AssetId::new();
        let base_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.txt"]
"#,
        ))
        .unwrap();
        let override_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.other"]
labels = ["stale_label"]
"#,
        ))
        .unwrap();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(OtherLoader);
        server.add_catalog(base_catalog);

        let original = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(original.get().unwrap().content, "old");
        server.drain_events();

        server.add_catalog(override_catalog);
        let group = server.load_label("stale_label");

        assert_eq!(group.total_count(), 1);
        assert_eq!(group.asset_ids(), vec![id]);
        assert_eq!(group.failed_count(), 1);
        assert!(group.has_failed());
        assert_eq!(original.state(), HandleState::Loaded);
        assert_eq!(original.get().unwrap().content, "old");
        assert!(server.drain_events().iter().any(
            |event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)
        ));
    }

    #[test]
    fn load_group_reports_failed_existing_handle_type_mismatch() {
        let id = AssetId::new();
        let base_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.txt"]
"#,
        ))
        .unwrap();
        let override_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.other"]
"#,
        ))
        .unwrap();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(OtherLoader);
        server.add_catalog(base_catalog);

        let original = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(original.get().unwrap().content, "old");
        server.drain_events();

        server.add_catalog(override_catalog);
        let group = server.load_group(GroupId(2));

        assert_eq!(group.total_count(), 1);
        assert_eq!(group.asset_ids(), vec![id]);
        assert_eq!(group.failed_count(), 1);
        assert!(group.has_failed());
        assert_eq!(original.state(), HandleState::Loaded);
        assert_eq!(original.get().unwrap().content, "old");
        assert!(server.drain_events().iter().any(
            |event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)
        ));
    }

    #[test]
    fn load_by_key_untyped_rejects_existing_handle_type_mismatch() {
        let id = AssetId::new();
        let base_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.txt"]
"#,
        ))
        .unwrap();
        let override_catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["asset.other"]
"#,
        ))
        .unwrap();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(OtherLoader);
        server.add_catalog(base_catalog);

        let original = server.load_from_bytes::<TextAsset>(id, b"old");
        assert_eq!(original.state(), HandleState::Loaded);

        server.add_catalog(override_catalog);
        let err = server
            .load_by_key_untyped("asset.other")
            .expect_err("stale existing handle should not satisfy new catalog type");

        assert!(matches!(
            err,
            AssetError::TypeMismatch {
                id: error_id,
                requested,
                ..
            } if error_id == id && requested == "OtherAsset"
        ));
        assert_eq!(original.state(), HandleState::Loaded);
        assert_eq!(original.get().unwrap().content, "old");
    }

    #[test]
    fn load_by_id_untyped_loads_from_catalog() {
        let id = AssetId::new();
        let catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["asset.txt"]
"#,
        ))
        .unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let untyped = server.load_by_id_untyped(id).unwrap();

        let start = std::time::Instant::now();
        while untyped.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("untyped asset load timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        let typed = untyped
            .typed::<TextAsset>()
            .expect("handle type should match");
        assert_eq!(typed.get().unwrap().content, "hello");
    }

    #[test]
    fn load_label_empty_returns_empty_group() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let group = server.load_label("nonexistent_label");
        assert_eq!(group.total_count(), 0);
        assert!(group.is_complete());
    }

    #[test]
    fn load_label_reuses_existing_handles() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["a.txt"]
labels = ["level_1"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let _pre_loaded = server.load::<TextAsset>(id);
        let group = server.load_label("level_1");
        assert_eq!(group.total_count(), 1);
    }

    #[test]
    fn load_group_loads_by_group_id() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let id3 = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "g1.bin"
compression = "none"

[[groups]]
id = 2
file = "g2.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["a.txt"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["b.txt"]

[[entries]]
asset_id = "{id3}"
type_name = "TextAsset"
content_group = 2
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["c.txt"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id1, b"a".to_vec());
        provider.insert(id2, b"b".to_vec());
        provider.insert(id3, b"c".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let group = server.load_group(GroupId(1));
        assert_eq!(group.total_count(), 2);
        let ids = group.asset_ids();
        assert!(ids.contains(&id1));
        assert!(ids.contains(&id2));
        assert!(!ids.contains(&id3));
    }

    #[test]
    fn preload_sets_critical_priority() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "g.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["a.txt"]
labels = ["preload_me"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let group = server.preload("preload_me");
        assert_eq!(group.total_count(), 1);
        assert_eq!(server.priority(id), PriorityTier::Critical);
    }

    #[test]
    fn preload_empty_label_no_panic() {
        let server = AssetServer::new();
        let group = server.preload("nonexistent");
        assert_eq!(group.total_count(), 0);
        assert!(group.is_complete());
    }

    // -----------------------------------------------------------------------
    // unload_label tests
    // -----------------------------------------------------------------------

    #[test]
    fn unload_label_removes_cached_handles() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 100
keys = ["a.txt"]
labels = ["test_label"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 200
keys = ["b.txt"]
labels = ["test_label"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id1, b"hello".to_vec());
        provider.insert(id2, b"world".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        // Load assets via label.
        let _group = server.load_label("test_label");

        // Wait for both to load.
        let start = std::time::Instant::now();
        loop {
            let h1_loaded = server
                .get_handle::<TextAsset>(id1)
                .map(|h| h.state() == HandleState::Loaded)
                .unwrap_or(false);
            let h2_loaded = server
                .get_handle::<TextAsset>(id2)
                .map(|h| h.state() == HandleState::Loaded)
                .unwrap_or(false);
            if h1_loaded && h2_loaded {
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for assets to load");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        // Unload the label.
        let count = server.unload_label("test_label");
        assert_eq!(count, 2);

        // Handles should be removed from the server's map.
        assert!(server.get_handle::<TextAsset>(id1).is_none());
        assert!(server.get_handle::<TextAsset>(id2).is_none());
    }

    #[test]
    fn unload_label_adds_loaded_to_eviction_pool() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 256
keys = ["a.txt"]
labels = ["test_label"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"hello".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let _group = server.load_label("test_label");

        // Wait for the asset to load.
        let start = std::time::Instant::now();
        loop {
            if server
                .get_handle::<TextAsset>(id)
                .map(|h| h.state() == HandleState::Loaded)
                .unwrap_or(false)
            {
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for asset to load");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(server.eviction_pool_bytes(), 0);

        server.unload_label("test_label");

        // Asset should now be in the eviction pool with its uncompressed_size.
        assert_eq!(server.eviction_pool_bytes(), 256);
    }

    #[test]
    fn unload_label_does_not_affect_other_labels() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 100
keys = ["a.txt"]
labels = ["label_a"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 200
keys = ["b.txt"]
labels = ["label_b"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(id1, b"hello".to_vec());
        provider.insert(id2, b"world".to_vec());

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let _g1 = server.load_label("label_a");
        let _g2 = server.load_label("label_b");

        // Wait for both to load.
        let start = std::time::Instant::now();
        loop {
            let h1_loaded = server
                .get_handle::<TextAsset>(id1)
                .map(|h| h.state() == HandleState::Loaded)
                .unwrap_or(false);
            let h2_loaded = server
                .get_handle::<TextAsset>(id2)
                .map(|h| h.state() == HandleState::Loaded)
                .unwrap_or(false);
            if h1_loaded && h2_loaded {
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("timed out waiting for assets to load");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        // Unload only label_a.
        let count = server.unload_label("label_a");
        assert_eq!(count, 1);

        // label_a asset should be gone from handles.
        assert!(server.get_handle::<TextAsset>(id1).is_none());
        // label_b asset should still be present.
        assert!(server.get_handle::<TextAsset>(id2).is_some());
    }

    #[test]
    fn unload_label_skips_in_flight_loads() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 100
keys = ["a.txt"]
labels = ["test_label"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
        // No data in provider -- the load will fail eventually, but right
        // after calling load_label the handle will be in Loading state.
        let provider = MemoryProvider::new();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let _group = server.load_label("test_label");

        // Immediately try to unload -- asset should still be Loading.
        let count = server.unload_label("test_label");
        assert_eq!(count, 0, "in-flight load should not be unloaded");

        // Handle should still be in the server's map.
        assert!(server.get_untyped_handle(id).is_some());
    }

    #[test]
    fn unload_label_nonexistent_returns_zero() {
        let server = AssetServer::new();
        let count = server.unload_label("nonexistent");
        assert_eq!(count, 0);
    }

    #[test]
    fn unload_label_sync_loaded_assets() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let id3 = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 50
keys = ["a.txt"]
labels = ["batch"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 75
keys = ["b.txt"]
labels = ["batch"]

[[entries]]
asset_id = "{id3}"
type_name = "TextAsset"
content_group = 1
offset = 10
compressed_size = 5
uncompressed_size = 100
keys = ["c.txt"]
labels = ["other"]
"#
        );

        let catalog = TomlCatalog::from_toml(&toml_str).unwrap();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(catalog);

        // Load synchronously via load_from_bytes so no async needed.
        server.load_from_bytes::<TextAsset>(id1, b"hello");
        server.load_from_bytes::<TextAsset>(id2, b"world");
        server.load_from_bytes::<TextAsset>(id3, b"other");

        // All three should be loaded.
        assert_eq!(
            server.get_handle::<TextAsset>(id1).unwrap().state(),
            HandleState::Loaded
        );
        assert_eq!(
            server.get_handle::<TextAsset>(id2).unwrap().state(),
            HandleState::Loaded
        );
        assert_eq!(
            server.get_handle::<TextAsset>(id3).unwrap().state(),
            HandleState::Loaded
        );

        // Unload "batch" label.
        let count = server.unload_label("batch");
        assert_eq!(count, 2);

        // "batch" assets removed, "other" still present.
        assert!(server.get_handle::<TextAsset>(id1).is_none());
        assert!(server.get_handle::<TextAsset>(id2).is_none());
        assert!(server.get_handle::<TextAsset>(id3).is_some());

        // Eviction pool should contain both batch assets.
        assert_eq!(server.eviction_pool_bytes(), 50 + 75);
    }

    #[test]
    fn mark_missing_transitions_loaded_handle() {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let id = AssetId::new();
        let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
        assert_eq!(handle.state(), HandleState::Loaded);

        server.mark_missing(id);
        assert_eq!(handle.state(), HandleState::Missing);
        assert!(
            handle.get().is_none(),
            "data should be cleared after mark_missing"
        );

        let events = server.drain_events();
        let has_removed = events
            .iter()
            .any(|e| matches!(e, AssetEvent::Removed { id: eid } if *eid == id));
        assert!(has_removed, "should emit Removed event");
    }

    #[test]
    fn mark_missing_untracked_asset_is_noop() {
        let server = AssetServer::new();
        let id = AssetId::new();
        // Should not panic.
        server.mark_missing(id);
        assert!(server.drain_events().is_empty());
    }

    #[test]
    fn load_uri_resolves_and_loads() {
        let project_dir =
            std::env::temp_dir().join(format!("acacia-uri-test-{}", std::process::id()));
        let assets_dir = project_dir.join("Assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        std::fs::write(assets_dir.join("test.txt"), b"uri content").unwrap();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);

        let id = AssetId::new();
        let handle = server
            .load_uri::<TextAsset>(id, &project_dir, "assets://test.txt")
            .expect("load_uri should succeed");

        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "uri content");

        let _ = std::fs::remove_dir_all(&project_dir);
    }

    #[test]
    fn load_uri_invalid_scheme_fails() {
        let server = AssetServer::new();
        let id = AssetId::new();
        let result =
            server.load_uri::<TextAsset>(id, std::path::Path::new("/proj"), "file://test.txt");
        assert!(result.is_err());
    }
}
