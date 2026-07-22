impl AssetServer {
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
            .loader_registration_for_type(
                rust_type_id,
                loader_extension.as_deref(),
                catalog_entry.is_some_and(catalog_entry_has_fragment),
            )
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
        exact_extension: bool,
    ) -> Option<&LoaderRegistration> {
        let registrations = self.loaders.get(&rust_type_id)?;
        if !exact_extension && registrations.len() == 1 {
            return registrations.first();
        }
        let extension = extension?;
        registrations
            .iter()
            .find(|registration| registration.extensions.iter().any(|ext| ext == extension))
    }

    fn loader_registration_for_asset<T: Asset>(
        &self,
        entry: Option<&crate::catalog::CatalogEntry>,
    ) -> Option<&LoaderRegistration> {
        let extension = entry.and_then(catalog_entry_extension);
        self.loader_registration_for_type(
            TypeId::of::<T>(),
            extension.as_deref(),
            entry.is_some_and(catalog_entry_has_fragment),
        )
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
        self.catalogs.resolve_key(key)
    }

    fn ensure_catalog_type_matches<T: Asset>(
        &self,
        entry: &crate::catalog::CatalogEntry,
    ) -> Result<(), AssetError> {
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
}
