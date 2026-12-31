use alloc::sync::Arc;
use core::any::TypeId;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use acacia_core::{Asset, AssetId};

use crate::catalog::ComposableCatalog;
use crate::error::AssetError;
use crate::eviction::LruPool;
use crate::handle::{Handle, UntypedHandle};
use crate::loader::AssetLoader;
use crate::provider::AssetProvider;
use crate::registry::AssetMap;

use super::{
    AssetFrameDemand, AssetServer, AssetWorkSender, DependencyStarter, LoaderRegistration, LoaderWrapper, StandIn,
    normalize_asset_ids,
};

impl AssetServer {
    pub fn new() -> AssetServer {
        #[cfg(all(not(target_arch = "wasm32"), feature = "async-loading"))]
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .thread_name("acacia-asset")
            .enable_all()
            .build()
            .expect("failed to create asset runtime");

        let frame_demand = AssetFrameDemand::new();
        let (event_queue, event_rx) = crate::registry::queue();
        let event_tx = AssetWorkSender::new(event_queue, frame_demand.clone());
        let (pending_queue, pending_rx) = crate::registry::queue();
        let pending_tx = AssetWorkSender::new(pending_queue, frame_demand.clone());
        #[cfg(feature = "hot-reload")]
        let (reload_queue, reload_rx) = crate::registry::queue();
        #[cfg(feature = "hot-reload")]
        let reload_tx = AssetWorkSender::new(reload_queue, frame_demand.clone());

        AssetServer {
            catalogs: ComposableCatalog::new(),
            loaders: HashMap::new(),
            providers: Vec::new(),
            handles: AssetMap::new(),
            load_records: AssetMap::new(),
            discovered_dependencies: AssetMap::new(),
            reported_failures: std::sync::Mutex::new(HashSet::new()),
            #[cfg(all(not(target_arch = "wasm32"), feature = "async-loading"))]
            runtime,
            event_tx,
            event_rx,
            frame_demand,
            #[cfg(feature = "hot-reload")]
            reload_tx,
            #[cfg(feature = "hot-reload")]
            reload_rx,
            dep_starters: HashMap::new(),
            stand_ins: HashMap::new(),
            pending_tx,
            pending_rx,
            pending_completions: std::sync::Mutex::new(Vec::new()),
            eviction_pool: std::sync::Mutex::new(LruPool::new()),
            priorities: AssetMap::new(),
            #[cfg(feature = "authoring")]
            project_imports: None,
            #[cfg(feature = "authoring")]
            dropped_dependencies: None,
            #[cfg(feature = "authoring")]
            dropped_asset_types: None,
            #[cfg(feature = "authoring")]
            pending_import_refresh: std::sync::Mutex::new(HashSet::new()),
            #[cfg(feature = "authoring")]
            active_import_loads: Arc::new(std::sync::Mutex::new(HashSet::new())),
            residency: Arc::default(),
        }
    }

    pub(crate) fn connect_frame_demand(&self, demand: acacia_app::FrameDemand) {
        self.frame_demand.connect(demand);
        let has_pending_work = self.event_rx.len() > 0 || self.pending_rx.len() > 0;
        #[cfg(feature = "hot-reload")]
        let has_pending_work = has_pending_work || self.reload_rx.len() > 0;
        if has_pending_work {
            self.frame_demand.request_frame();
        }
    }

    /// Register a typed asset loader. It takes the place of a stand-in for
    /// the same catalog type.
    pub fn register_loader<L: AssetLoader>(&mut self, loader: L) {
        self.refuse_stand_in(L::Asset::TYPE_NAME);
        self.add_loader(loader);
    }

    pub(crate) fn register_stand_in_loader<L: AssetLoader>(&mut self, loader: L) {
        if let Entry::Vacant(entry) = self.stand_ins.entry(L::Asset::TYPE_NAME) {
            entry.insert(StandIn::Serves(TypeId::of::<L::Asset>()));
            self.add_loader(loader);
        }
    }

    /// Every loader of the Rust type a stand-in serves is that stand-in: a
    /// loader of the type's own would have refused it.
    pub(crate) fn refuse_stand_in(&mut self, type_name: &'static str) {
        if let Some(StandIn::Serves(type_id)) = self.stand_ins.insert(type_name, StandIn::Refused) {
            self.dep_starters.remove(type_name);
            self.loaders.remove(&type_id);
        }
    }

    fn add_loader<L: AssetLoader>(&mut self, loader: L) {
        let type_id = TypeId::of::<L::Asset>();
        let type_name = L::Asset::TYPE_NAME;
        let extensions: Vec<String> = loader.extensions().iter().map(|ext| (*ext).to_string()).collect();

        if self.loaders.get(&type_id).is_some_and(|registrations| {
            registrations
                .iter()
                .any(|registration| registration.type_name == type_name && registration.extensions == extensions)
        }) {
            return;
        }

        fn start_dep<T: Asset>(server: &AssetServer, id: AssetId) -> Result<(), AssetError> {
            let handle = server.load_inner::<T>(id, false);
            if handle.state() == acacia_core::AssetState::Failed {
                let error = handle
                    .error()
                    .as_deref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "dependency failed to start".to_string());
                return Err(AssetError::Provider(error));
            }
            Ok(())
        }

        fn start_early_dep<T: Asset>(server: &AssetServer, id: AssetId) -> Option<Vec<AssetId>> {
            let source = server.load_source::<T>(id).ok()?;
            server.ensure_catalog_type_matches::<T>(source.entry).ok()?;
            let (handle, created) = server.claim_handle::<T>(id, Some(source.entry));
            let dependencies = if created {
                server.read_and_decode(&handle, source)
            } else {
                Vec::new()
            };
            (handle.state() != acacia_core::AssetState::Failed).then_some(dependencies)
        }

        #[cfg(feature = "authoring")]
        fn retry_dep<T: Asset>(server: &AssetServer, id: AssetId) {
            server.retry_inner::<T>(id, false);
        }

        self.dep_starters.insert(
            type_name.to_string(),
            DependencyStarter {
                rust_type_id: type_id,
                start_early: start_early_dep::<L::Asset>,
                start: start_dep::<L::Asset>,
                #[cfg(feature = "authoring")]
                retry: retry_dep::<L::Asset>,
            },
        );
        self.loaders.entry(type_id).or_default().push(LoaderRegistration {
            loader: Arc::new(LoaderWrapper { loader }),
            type_name,
            extensions,
        });
    }

    /// The catalog type names of every registered loader, in no fixed order.
    pub fn loader_type_names(&self) -> impl Iterator<Item = &str> {
        self.dep_starters.keys().map(String::as_str)
    }

    /// Add a catalog for asset resolution.
    pub fn add_catalog(&mut self, catalog: impl crate::catalog::Catalog + 'static) {
        self.catalogs.add(Box::new(catalog));
    }

    /// Add a provider for fetching asset bytes.
    pub fn add_provider(&mut self, provider: impl AssetProvider) {
        self.providers.push(Arc::new(provider));
    }

    pub(super) fn drops_asset_type(&self, type_name: &str) -> bool {
        #[cfg(feature = "authoring")]
        {
            self.dropped_asset_types.as_ref().is_some_and(|drops| drops(type_name))
        }
        #[cfg(not(feature = "authoring"))]
        {
            let _ = type_name;
            false
        }
    }

    /// Load an asset by its `AssetId`. If catalog/provider are available,
    /// the load uses the internal runtime when `async-loading` is enabled and
    /// runs synchronously otherwise.
    /// Returns an existing handle if this ID is already loading/loaded.
    pub fn load<T: Asset>(&self, id: AssetId) -> Handle<T> {
        self.load_inner::<T>(id, true)
    }

    fn load_inner<T: Asset>(&self, id: AssetId, check_dropped: bool) -> Handle<T> {
        let catalog_entry = self.catalogs.resolve_id(id).cloned();
        if let Some(entry) = catalog_entry.as_ref() {
            if check_dropped && self.drops_asset_type(&entry.type_name) {
                return self.failed_handle::<T>(id, AssetError::NotFound(format!("no catalog entry for {id}")));
            }
            if let Err(err) = self.ensure_catalog_type_matches::<T>(entry) {
                return self.failed_handle::<T>(id, err);
            }
        }

        let (handle, created) = self.claim_handle::<T>(id, catalog_entry.as_ref());
        if created {
            self.start_load::<T>(&handle);
        }
        handle
    }

    /// The handle that tracks `id` as a `T`, and whether this call made it:
    /// its caller then starts the load. An id tracked as another type gives a
    /// failed handle.
    fn claim_handle<T: Asset>(&self, id: AssetId, entry: Option<&crate::catalog::CatalogEntry>) -> (Handle<T>, bool) {
        // Claim the id under one lock: `created` is set only on the branch
        // that actually inserted, so two threads racing here cannot both go on
        // to start the load. `record_load` touches a different map and runs
        // after the claim, once no lock is held.
        let mut created: Option<Handle<T>> = None;
        let (existing, inserted) = self.handles.get_or_insert_with(id, || {
            let handle = Handle::<T>::tracked(id, Arc::clone(&self.residency));
            let untyped = UntypedHandle::from_typed(&handle);
            created = Some(handle);
            untyped
        });
        match created {
            Some(handle) if inserted => {
                self.record_load::<T>(id, entry);
                (handle, true)
            }
            _ => {
                if let Some(typed) = existing.typed::<T>() {
                    return (typed, false);
                }
                let actual = self
                    .load_records
                    .get(&id)
                    .map(|record| record.display_type_name())
                    .unwrap_or_else(|| existing.asset_type_name().to_string());
                (self.failed_type_mismatch_handle::<T>(id, actual), false)
            }
        }
    }

    /// Load an asset by key string.
    pub fn load_key<T: Asset>(&self, key: &str) -> Result<Handle<T>, AssetError> {
        let entry = self
            .resolve_catalog_key(key)
            .filter(|entry| !self.drops_asset_type(&entry.type_name))
            .ok_or_else(|| AssetError::NotFound(format!("key not found: {key}")))?;
        self.ensure_catalog_type_matches::<T>(entry)?;
        let id = entry.asset_id;
        Ok(self.load::<T>(id))
    }

    /// Retry a failed or missing catalog asset while preserving its shared
    /// handle identity. Loaded and in-flight handles are returned unchanged.
    pub fn retry<T: Asset>(&self, id: AssetId) -> Handle<T> {
        self.retry_inner::<T>(id, true)
    }

    fn retry_inner<T: Asset>(&self, id: AssetId, check_dropped: bool) -> Handle<T> {
        if check_dropped
            && self
                .catalogs
                .resolve_id(id)
                .is_some_and(|entry| self.drops_asset_type(&entry.type_name))
        {
            return self.failed_handle::<T>(id, AssetError::NotFound(format!("no catalog entry for {id}")));
        }
        let handle = self.load_inner::<T>(id, check_dropped);
        if handle.prepare_retry() {
            self.reported_failures
                .lock()
                .expect("asset diagnostics lock poisoned")
                .remove(&id);
            self.eviction_pool
                .lock()
                .expect("eviction_pool lock poisoned")
                .remove(id);
            self.start_load::<T>(&handle);
        }
        handle
    }

    /// Load an asset by canonical `project://` URI, resolving it against
    /// `project_root`, then load the bytes synchronously.
    #[cfg(feature = "development")]
    pub fn load_uri<T: Asset>(
        &self,
        id: AssetId,
        project_root: &std::path::Path,
        uri: &str,
    ) -> Result<Handle<T>, AssetError> {
        let path =
            acacia_asset::resolve_assets_uri(project_root, uri).map_err(|e| AssetError::NotFound(e.to_string()))?;
        let bytes = std::fs::read(&path).map_err(AssetError::from)?;
        Ok(self.load_from_bytes::<T>(id, &bytes))
    }

    /// Load an asset synchronously from bytes. Bypasses catalogs/providers.
    pub fn load_from_bytes<T: Asset>(&self, id: AssetId, bytes: &[u8]) -> Handle<T> {
        let catalog_entry = self.catalogs.resolve_id(id).cloned();
        if let Some(entry) = catalog_entry.as_ref()
            && let Err(err) = self.ensure_catalog_type_matches::<T>(entry)
        {
            return self.failed_handle::<T>(id, err);
        }

        // Claim the id under one lock: `created` is set only on the branch
        // that actually inserted, so two threads racing here cannot both go on
        // to start the load. `record_load` touches a different map and runs
        // after the claim, once no lock is held.
        let mut created: Option<Handle<T>> = None;
        let (existing, inserted) = self.handles.get_or_insert_with(id, || {
            let handle = Handle::<T>::tracked(id, Arc::clone(&self.residency));
            let untyped = UntypedHandle::from_typed(&handle);
            created = Some(handle);
            untyped
        });
        let (handle, should_load) = match created {
            Some(handle) if inserted => {
                self.record_load::<T>(id, catalog_entry.as_ref());
                (handle, true)
            }
            _ => {
                if let Some(typed) = existing.typed::<T>() {
                    return typed;
                }
                let actual = self
                    .load_records
                    .get(&id)
                    .map(|record| record.display_type_name())
                    .unwrap_or_else(|| existing.asset_type_name().to_string());
                return self.failed_type_mismatch_handle::<T>(id, actual);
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
        self.handles.get(&id).and_then(|entry| entry.typed::<T>())
    }

    /// Resolves `handle` to the canonical handle carrying loaded data: keeps a
    /// handle that already holds data as-is, and resolves a bare handle
    /// through `server` when one is present.
    pub fn canonical_handle<T: Asset>(server: Option<&Self>, handle: &Handle<T>) -> Handle<T> {
        if handle.get().is_some() {
            return handle.clone();
        }
        server.map_or_else(
            || handle.clone(),
            |server| {
                server
                    .get_handle::<T>(handle.id())
                    .unwrap_or_else(|| server.load::<T>(handle.id()))
            },
        )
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
            .filter(|entry| !self.drops_asset_type(&entry.type_name))
            .ok_or_else(|| AssetError::NotFound(format!("asset id not found: {id}")))?;
        let group = self.catalogs.group_descriptor(entry.content_group).ok_or_else(|| {
            AssetError::NotFound(format!(
                "group descriptor not found for asset {id} (group {:?})",
                entry.content_group
            ))
        })?;
        let provider = self
            .find_provider(group, entry)
            .ok_or_else(|| AssetError::NotFound(format!("no provider holds asset {id} in group {}", group.file)))?;
        provider.fetch(group, entry)
    }

    /// Resolve a catalog key without loading its payload or creating a handle.
    pub fn key_to_id(&self, key: &str) -> Option<AssetId> {
        self.resolve_catalog_key(key).map(|entry| entry.asset_id)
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

    /// Look up the registered catalog type name of a currently resident handle,
    /// including anonymous assets minted at runtime without a catalog entry.
    pub fn resident_type_name(&self, id: AssetId) -> Option<String> {
        self.load_records
            .get(&id)
            .map(|record| record.registered_type_name.to_owned())
    }

    /// Count resident (tracked) assets with the registered catalog type name.
    /// Backs the script-facing `Assets.ResidentCount<T>()`
    /// diagnostic: it counts every resident asset of the type — authored assets
    /// loaded from the catalog AND anonymous assets minted by scripts (e.g.
    /// `Mesh.Create`), because each load records its asset's catalog type name
    /// regardless of whether a catalog entry exists. The load-record map
    /// is kept in lockstep with the live handle map on load/release/eviction, so
    /// this is the true resident count, not a high-water mark.
    pub fn resident_count_by_type_name(&self, type_name: &str) -> usize {
        self.load_records
            .snapshot()
            .iter()
            .filter(|(_, record)| record.registered_type_name == type_name)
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
    pub fn entry_ids_matching(&self, mut predicate: impl FnMut(&crate::catalog::CatalogEntry) -> bool) -> Vec<AssetId> {
        self.catalogs
            .all_entries()
            .into_iter()
            .filter(|entry| predicate(entry))
            .map(|entry| entry.asset_id)
            .collect()
    }

    /// Return catalog dependencies and dependencies discovered while decoding.
    pub fn dependencies_of(&self, id: AssetId) -> Vec<AssetId> {
        let mut dependencies = self
            .catalogs
            .resolve_id(id)
            .map(|entry| entry.dependencies.clone())
            .unwrap_or_default();
        if let Some(discovered) = self.discovered_dependencies.get(&id) {
            dependencies.extend(discovered);
        }
        normalize_asset_ids(&mut dependencies);
        dependencies
    }

    /// Shared engine diagnostics for a settled reference, including activation
    /// before the normal event tick. The queued failure remains available.
    #[doc(hidden)]
    pub fn report_failure_once(&self, id: AssetId, error: Option<&AssetError>) {
        if !self
            .reported_failures
            .lock()
            .expect("asset diagnostics lock poisoned")
            .insert(id)
        {
            return;
        }
        let path = self.id_to_path(id).unwrap_or_else(|| id.to_string());
        match error {
            Some(error) => tracing::error!("asset '{path}' failed to load: {error}"),
            None => tracing::error!("asset '{path}' is missing"),
        }
    }

    /// Return assets with catalog or decoded dependencies on `id`.
    pub fn dependents_of(&self, id: AssetId) -> Vec<AssetId> {
        let mut dependents: Vec<AssetId> = self
            .catalogs
            .all_entries()
            .into_iter()
            .filter(|entry| entry.dependencies.contains(&id))
            .map(|entry| entry.asset_id)
            .collect();
        for (parent, dependencies) in self.discovered_dependencies.snapshot() {
            if dependencies.contains(&id) {
                dependents.push(parent);
            }
        }
        normalize_asset_ids(&mut dependents);
        dependents
    }
}
