use alloc::sync::Arc;
use core::any::TypeId;

use acacia_core::{Asset, AssetId, AssetTypeId};

use crate::error::AssetError;
use crate::handle::{Handle, UntypedHandle};
use crate::loader::LoadContext;

use super::{
    AssetEvent, AssetLoadRecord, AssetServer, FailedGroupAsset, LoaderRegistration, PendingCompletion, PendingLoad,
    catalog_entry_extension, catalog_entry_requires_exact_extension, normalize_asset_ids,
};

impl AssetServer {
    /// Perform a synchronous reload of the asset identified by `asset_id` using
    /// `new_bytes`. Finds the existing handle, decodes via the registered loader,
    /// swaps in the new data, and pushes a `Reloaded` event.
    ///
    /// If the reload produces dependencies that are not loaded yet, the decoded
    /// data is parked in a pending load and the swap completes through
    /// `PendingCompletion::Reload` once they arrive; the existing asset data
    /// stays in place until then.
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
            Some(h) => h,
            None => return Ok(()),
        };

        let load_record = self
            .load_records
            .get(&asset_id)
            .ok_or_else(|| AssetError::NoLoader(format!("no load record for {}", untyped.asset_type_name())))?;
        let rust_type_id = load_record.rust_type_id;

        let catalog_entry = self.catalogs.resolve_id(asset_id);
        if let Some(entry) = catalog_entry {
            self.ensure_reload_catalog_type_matches(entry, &load_record)?;
        }
        let loader_extension = catalog_entry
            .and_then(catalog_entry_extension)
            .or_else(|| load_record.loader_extension.as_deref().map(str::to_string));
        let registration = self
            .loader_registration_for_type(
                rust_type_id,
                loader_extension.as_deref(),
                catalog_entry.is_some_and(catalog_entry_requires_exact_extension),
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
                        .map(|handle| handle.state() != acacia_core::AssetState::Loaded)
                        .unwrap_or(true)
                })
                .collect();
            if !unloaded.is_empty() {
                let pending = PendingLoad {
                    parent_id: asset_id,
                    parent_handle: untyped,
                    decoded_data: boxed,
                    resident_footprint: ctx.resident_footprint,
                    dep_ids: dependencies,
                    asset_type_id: load_record.asset_type_id,
                    completion: PendingCompletion::Reload,
                };
                self.begin_pending_load(pending);
                return Ok(());
            }
        }

        if untyped.erased_reload_with_footprint(boxed, ctx.resident_footprint) {
            self.discovered_dependencies.insert(asset_id, dependencies);
            self.push_event_sync(AssetEvent::Reloaded { id: asset_id });
            return Ok(());
        }

        Err(AssetError::TypeMismatch {
            id: asset_id,
            requested: registration.type_name.to_string(),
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

    pub(super) fn loader_registration_for_asset<T: Asset>(
        &self,
        entry: Option<&crate::catalog::CatalogEntry>,
    ) -> Option<&LoaderRegistration> {
        let extension = entry.and_then(catalog_entry_extension);
        self.loader_registration_for_type(
            TypeId::of::<T>(),
            extension.as_deref(),
            entry.is_some_and(catalog_entry_requires_exact_extension),
        )
    }

    /// Drain all pending events, including async completions from the channel.
    pub fn drain_events(&self) -> Vec<AssetEvent> {
        let mut all = Vec::with_capacity(self.event_rx.len());
        while let Some(event) = self.event_rx.try_recv() {
            if let AssetEvent::Failed { id, error } = &event {
                self.report_failure_once(*id, Some(error));
            }
            all.push(event);
        }
        all
    }

    pub(super) fn push_event_sync(&self, event: AssetEvent) {
        if let AssetEvent::Failed { id, error } = &event {
            self.report_failure_once(*id, Some(error));
        }
        self.event_tx.send(event);
    }

    pub(super) fn resolve_catalog_key(&self, key: &str) -> Option<&crate::catalog::CatalogEntry> {
        self.catalogs.resolve_key(key)
    }

    pub(super) fn ensure_catalog_type_matches<T: Asset>(
        &self,
        entry: &crate::catalog::CatalogEntry,
    ) -> Result<(), AssetError> {
        if entry.type_name == T::TYPE_NAME {
            return Ok(());
        }

        Err(AssetError::TypeMismatch {
            id: entry.asset_id,
            requested: T::TYPE_NAME.to_string(),
            actual: entry.type_name.clone(),
        })
    }

    pub(super) fn failed_handle<T: Asset>(&self, id: AssetId, err: AssetError) -> Handle<T> {
        let handle = Handle::<T>::new(id);
        let err = Arc::new(err);
        handle.set_loading();
        handle.set_failed(Arc::clone(&err));
        self.push_event_sync(AssetEvent::Failed { id, error: err });
        handle
    }

    pub(super) fn failed_type_mismatch_handle<T: Asset>(&self, id: AssetId, actual: String) -> Handle<T> {
        self.failed_handle::<T>(
            id,
            AssetError::TypeMismatch {
                id,
                requested: T::TYPE_NAME.to_string(),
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
        load_record: &AssetLoadRecord,
    ) -> Result<(), AssetError> {
        let catalog_type = entry.type_name.trim();
        if catalog_type.is_empty() {
            return Ok(());
        }

        if load_record.registered_type_name == catalog_type {
            return Ok(());
        }

        Err(AssetError::TypeMismatch {
            id: entry.asset_id,
            requested: load_record.registered_type_name.to_string(),
            actual: catalog_type.to_string(),
        })
    }

    pub(super) fn append_group_handle_for_entry(
        &self,
        entry: &crate::catalog::CatalogEntry,
        handles: &mut Vec<(AssetId, UntypedHandle)>,
    ) {
        let id = entry.asset_id;
        if let Some(existing) = self.handles.get(&id) {
            match self.dependency_starter_for(entry) {
                Ok(starter) if existing.asset_type_id() == starter.rust_type_id => {
                    if existing.state() == acacia_core::AssetState::Missing {
                        let handle = self
                            .failed_group_untyped_handle(id, AssetError::NotFound(format!("asset {id} is missing")));
                        handles.push((id, handle));
                    } else {
                        handles.push((id, existing.clone()));
                    }
                }
                Ok(_) => {
                    let actual = self
                        .load_records
                        .get(&id)
                        .map(|record| record.display_type_name())
                        .unwrap_or_else(|| existing.asset_type_name().to_string());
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
            Ok(()) => match self.handles.get(&id) {
                Some(h) => {
                    handles.push((id, h));
                }
                _ => {
                    let handle = self.failed_group_untyped_handle(
                        id,
                        AssetError::Provider("dependency starter did not create a handle".to_string()),
                    );
                    handles.push((id, handle));
                }
            },
            Err(err) => match self.handles.get(&id) {
                Some(h) => {
                    handles.push((id, h));
                }
                _ => {
                    let handle = self.failed_group_untyped_handle(id, err);
                    handles.push((id, handle));
                }
            },
        }
    }

    pub(super) fn record_load<T: Asset>(&self, id: AssetId, entry: Option<&crate::catalog::CatalogEntry>) {
        self.load_records.insert(
            id,
            AssetLoadRecord {
                rust_type_id: TypeId::of::<T>(),
                rust_type_name: core::any::type_name::<T>(),
                asset_type_id: AssetTypeId::of::<T>(),
                catalog_type_name: entry.and_then(|entry| {
                    let name = entry.type_name.trim();
                    (!name.is_empty()).then(|| name.to_string())
                }),
                loader_extension: entry.and_then(catalog_entry_extension),
                registered_type_name: T::TYPE_NAME,
            },
        );
    }
}
