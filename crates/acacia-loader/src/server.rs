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
#[path = "server/tests.rs"]
mod tests;
