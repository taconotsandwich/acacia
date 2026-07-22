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
            #[cfg(feature = "hot-reload")]
            reload_requests: std::sync::Mutex::new(Vec::new()),
            dep_starters: HashMap::new(),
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

    /// Load an asset by canonical `project://` URI, resolving it against
    /// `project_root`, then load the bytes synchronously.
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
}
