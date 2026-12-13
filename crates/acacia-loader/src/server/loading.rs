use alloc::sync::Arc;

use acacia_core::{Asset, AssetId, AssetTypeId};

use crate::catalog::GroupDescriptor;
use crate::error::AssetError;
use crate::handle::{Handle, UntypedHandle};
use crate::loader::LoadContext;
use crate::provider::AssetProvider;

use super::{
    AssetEvent, AssetServer, DependencyStarter, PendingCompletion, PendingLoad, catalog_entry_extension,
    normalize_asset_ids, pending_dependency_cycle_ids,
};

impl AssetServer {
    pub(super) fn start_load<T: Asset>(&self, handle: &Handle<T>) {
        let id = handle.id();
        handle.set_loading();
        self.discovered_dependencies.remove(&id);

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
                let err = Arc::new(AssetError::NoLoader(core::any::type_name::<T>().to_string()));
                handle.set_failed(Arc::clone(&err));
                self.push_event_sync(AssetEvent::Failed { id, error: err });
                return;
            }
        };

        let provider = self.find_provider(&group_desc, &entry);
        let provider = match provider {
            Some(p) => p,
            None => {
                let err = Arc::new(AssetError::NotFound(format!(
                    "no provider holds asset {id} in group {}",
                    group_desc.file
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
        #[cfg(feature = "authoring")]
        let active_load = self.track_import_load(id);

        // Inner load step that decodes bytes through the handle + event
        // plumbing.
        let dispatch_loaded = move |bytes_result: Result<Vec<u8>, AssetError>| {
            #[cfg(feature = "authoring")]
            let _active_load = active_load;
            match bytes_result {
                Ok(bytes) => {
                    let mut ctx = LoadContext::new(id);
                    ctx.extension = ctx_extension;
                    match loader.load_erased(&bytes, &mut ctx) {
                        Ok(boxed) => {
                            let mut dependencies = catalog_dependencies;
                            dependencies.extend(ctx.dependencies);
                            normalize_asset_ids(&mut dependencies);

                            if dependencies.is_empty() {
                                match boxed.downcast::<T>() {
                                    Ok(asset) => {
                                        handle_clone.set_loaded_with_footprint(*asset, ctx.resident_footprint);
                                        tx.send(AssetEvent::Loaded {
                                            id,
                                            type_id: AssetTypeId::of::<T>(),
                                        });
                                    }
                                    _ => {
                                        let err = Arc::new(AssetError::Deserialize(
                                            "type mismatch after loading".to_string(),
                                        ));
                                        handle_clone.set_failed(Arc::clone(&err));
                                        tx.send(AssetEvent::Failed { id, error: err });
                                    }
                                }
                            } else {
                                let untyped = UntypedHandle::from_typed(&handle_clone);
                                ptx.send(PendingLoad {
                                    parent_id: id,
                                    parent_handle: untyped,
                                    decoded_data: boxed,
                                    resident_footprint: ctx.resident_footprint,
                                    dep_ids: dependencies,
                                    asset_type_id: AssetTypeId::of::<T>(),
                                    completion: PendingCompletion::Load,
                                });
                            }
                        }
                        Err(err) => {
                            let err = Arc::new(err);
                            handle_clone.set_failed(Arc::clone(&err));
                            tx.send(AssetEvent::Failed { id, error: err });
                        }
                    }
                }
                Err(err) => {
                    let err = Arc::new(err);
                    handle_clone.set_failed(Arc::clone(&err));
                    tx.send(AssetEvent::Failed { id, error: err });
                }
            }
        };

        #[cfg(all(not(target_arch = "wasm32"), feature = "async-loading"))]
        {
            self.runtime.spawn(async move {
                let result = tokio::task::spawn_blocking(move || provider.fetch(&group_desc, &fetch_entry)).await;
                let bytes_result = match result {
                    Ok(inner) => inner,
                    Err(join_err) => Err(AssetError::Provider(format!("task join error: {join_err}"))),
                };
                dispatch_loaded(bytes_result);
            });
        }

        #[cfg(any(target_arch = "wasm32", not(feature = "async-loading")))]
        {
            dispatch_loaded(provider.fetch(&group_desc, &fetch_entry));
        }
    }

    pub(super) fn load_bytes_sync<T: Asset>(&self, handle: &Handle<T>, bytes: &[u8]) {
        let id = handle.id();
        let catalog_entry = self.catalogs.resolve_id(id);
        let loader = match self.loader_registration_for_asset::<T>(catalog_entry) {
            Some(registration) => &registration.loader,
            None => {
                let err = Arc::new(AssetError::NoLoader(core::any::type_name::<T>().to_string()));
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
                    match boxed.downcast::<T>() {
                        Ok(asset) => {
                            handle.set_loaded_with_footprint(*asset, ctx.resident_footprint);
                            self.push_event_sync(AssetEvent::Loaded {
                                id,
                                type_id: AssetTypeId::of::<T>(),
                            });
                        }
                        _ => {
                            let err = Arc::new(AssetError::Deserialize("type mismatch after loading".to_string()));
                            handle.set_failed(Arc::clone(&err));
                            self.push_event_sync(AssetEvent::Failed { id, error: err });
                        }
                    }
                } else {
                    let untyped = UntypedHandle::from_typed(handle);
                    self.begin_pending_load(PendingLoad {
                        parent_id: id,
                        parent_handle: untyped,
                        decoded_data: boxed,
                        resident_footprint: ctx.resident_footprint,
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

    /// Whether a load this server started has yet to finish: a handle still
    /// loading, or a decoded asset still waiting on its dependencies.
    pub fn has_loads_in_flight(&self) -> bool {
        self.pending_rx.len() != 0
            || !self
                .pending_completions
                .lock()
                .expect("pending_completions lock poisoned")
                .is_empty()
            || self
                .handles
                .snapshot()
                .iter()
                .any(|(_, handle)| handle.state() == acacia_core::AssetState::Loading)
    }

    /// Process pending dependency loads. Called each frame by the tick system.
    ///
    /// 1. Drains newly completed loads that have unresolved dependencies,
    ///    starts loading each dependency, and parks them in pending_completions.
    /// 2. Checks all parked completions: if all deps are `Loaded`, transitions
    ///    the parent to `Loaded`. If any dep `Failed`, transitions parent to `Failed`.
    pub fn process_dependencies(&self) {
        // Phase 1: Drain new pending loads from provider-backed loads.
        while let Some(pending) = self.pending_rx.try_recv() {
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
                    .map(|h| h.state() == acacia_core::AssetState::Loaded)
                    .unwrap_or(false)
            });
            let any_failed = completions[i].dep_ids.iter().any(|dep_id| {
                self.handles
                    .get(dep_id)
                    .map(|h| h.state() == acacia_core::AssetState::Failed)
                    .unwrap_or(false)
            });
            let any_missing = completions[i].dep_ids.iter().any(|dep_id| {
                self.handles
                    .get(dep_id)
                    .map(|h| h.state() == acacia_core::AssetState::Missing)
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
        drop(completions);
        #[cfg(feature = "authoring")]
        self.process_import_refreshes();
    }

    pub(super) fn begin_pending_load(&self, pending: PendingLoad) {
        if pending.completion == PendingCompletion::Load {
            self.discovered_dependencies
                .insert(pending.parent_id, pending.dep_ids.clone());
        }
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
                    .erased_set_loaded_with_footprint(pending.decoded_data, pending.resident_footprint);
                self.push_event_sync(AssetEvent::Loaded {
                    id: pending.parent_id,
                    type_id: pending.asset_type_id,
                });
            }
            PendingCompletion::Reload => {
                if pending
                    .parent_handle
                    .erased_reload_with_footprint(pending.decoded_data, pending.resident_footprint)
                {
                    self.discovered_dependencies.insert(pending.parent_id, pending.dep_ids);
                    self.push_event_sync(AssetEvent::Reloaded { id: pending.parent_id });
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
    pub(super) fn load_dependency(&self, id: AssetId) -> Result<(), AssetError> {
        let entry = self
            .catalogs
            .resolve_id(id)
            .ok_or_else(|| AssetError::NotFound(format!("no catalog entry for dependency {id}")))?;

        let starter = self.dependency_starter_for(entry)?;

        if let Some(existing) = self.handles.get(&id) {
            if existing.asset_type_id() == starter.rust_type_id {
                if existing.state() == acacia_core::AssetState::Missing {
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
                    .unwrap_or_else(|| existing.asset_type_name().to_string()),
            });
        }

        (starter.start)(self, id)
    }

    pub(super) fn dependency_starter_for(
        &self,
        entry: &crate::catalog::CatalogEntry,
    ) -> Result<DependencyStarter, AssetError> {
        let type_name = entry.type_name.trim();
        if let Some(&starter) = self.dep_starters.get(type_name) {
            return Ok(starter);
        }

        Err(AssetError::NoLoader(format!(
            "no loader registered for dependency {} with catalog type {}",
            entry.asset_id, entry.type_name
        )))
    }

    pub(super) fn find_provider(
        &self,
        group: &GroupDescriptor,
        entry: &crate::catalog::CatalogEntry,
    ) -> Option<Arc<dyn AssetProvider>> {
        self.providers
            .iter()
            .find(|provider| provider.can_serve(group, entry))
            .cloned()
    }
}
