use alloc::sync::Arc;
use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;

use crate::provider::AssetProvider;

use super::{AssetEvent, AssetFrameDemand, AssetServer, PendingCompletion};

/// Whether a dependency goes, asked with the type names of an asset and of an
/// asset it depends on.
pub(super) type DropsDependency = dyn Fn(&str, &str) -> bool + Send + Sync;

/// Whether direct requests for an asset type act as if the asset were not
/// packed, asked with the asset's catalog type name.
pub(super) type DropsAssetType = dyn Fn(&str) -> bool + Send + Sync;

pub(super) struct ProjectImportMount {
    store: Arc<acacia_asset::ProjectImportStore>,
    target: acacia_asset::ImportTarget,
    catalog_index: usize,
    provider_index: usize,
}

pub(super) struct ImportLoadGuard {
    id: AssetId,
    active: Arc<std::sync::Mutex<HashSet<AssetId>>>,
    demand: AssetFrameDemand,
}

impl Drop for ImportLoadGuard {
    fn drop(&mut self) {
        self.active
            .lock()
            .expect("active import loads poisoned")
            .remove(&self.id);
        self.demand.request_frame();
    }
}

impl AssetServer {
    /// Mounts project imports without the dependencies this world's loaders
    /// never ask for. `drops` is asked with the type names of an asset and of
    /// an asset it depends on; where it holds, the loaded asset does not wait
    /// for the other one. Every later mount follows it.
    ///
    /// # Panics
    ///
    /// Once project imports are mounted: their dependencies are already
    /// decided.
    pub fn set_dropped_dependencies(&mut self, drops: impl Fn(&str, &str) -> bool + Send + Sync + 'static) {
        assert!(
            self.project_imports.is_none(),
            "project imports are mounted already: call set_dropped_dependencies before the first mount_project_imports"
        );
        self.dropped_dependencies = Some(Box::new(drops));
    }

    /// Answers direct load requests for matching catalog type names with
    /// [`crate::AssetError::NotFound`], while keeping the catalog entries for
    /// dependency diagnostics and inspection. `drops` is asked with an asset's
    /// catalog type name. Every later mount follows it.
    ///
    /// # Panics
    ///
    /// Once project imports are mounted: their asset filter is already
    /// decided.
    pub fn set_dropped_asset_types(&mut self, drops: impl Fn(&str) -> bool + Send + Sync + 'static) {
        assert!(
            self.project_imports.is_none(),
            "project imports are mounted already: call set_dropped_asset_types before the first mount_project_imports"
        );
        self.dropped_asset_types = Some(Box::new(drops));
    }

    pub(crate) fn drops_dependency(&self, asset_type: &str, dependency_type: &str) -> bool {
        self.dropped_dependencies
            .as_ref()
            .is_some_and(|drops| drops(asset_type, dependency_type))
    }

    pub(crate) fn replace_project_imports(
        &mut self,
        store: Arc<acacia_asset::ProjectImportStore>,
        target: acacia_asset::ImportTarget,
        catalog: crate::development::DevelopmentCatalog,
        provider: impl AssetProvider,
    ) {
        let previous = self.project_imports.as_ref();
        let old_published: HashMap<AssetId, acacia_asset::ManifestOutput> = previous
            .and_then(|mount| mount.store.manifest(&mount.target))
            .map(|old| {
                old.published_outputs()
                    .into_iter()
                    .map(|output| (output.asset_id, output))
                    .collect()
            })
            .unwrap_or_default();
        let new_published: HashMap<AssetId, acacia_asset::ManifestOutput> = store
            .manifest(&target)
            .map(|manifest| {
                manifest
                    .published_outputs()
                    .into_iter()
                    .map(|output| (output.asset_id, output))
                    .collect()
            })
            .unwrap_or_default();
        let mut changed = HashSet::new();
        let mut removed = Vec::new();
        for (id, output) in &new_published {
            let tracked = self.handles.get(id);
            let failed = tracked.as_ref().is_some_and(|handle| {
                matches!(
                    handle.state(),
                    acacia_core::AssetState::Failed | acacia_core::AssetState::Missing
                )
            });
            if tracked.is_some() && (old_published.get(id) != Some(output) || failed) {
                changed.insert(*id);
            }
        }
        for id in old_published.keys() {
            if !new_published.contains_key(id) {
                removed.push(*id);
            }
        }
        let (catalog_index, provider_index) = match previous {
            Some(previous) => {
                let indices = (previous.catalog_index, previous.provider_index);
                self.catalogs.replace(indices.0, Box::new(catalog));
                self.providers[indices.1] = Arc::new(provider);
                indices
            }
            None => {
                let catalog_index = self.catalogs.add(Box::new(catalog));
                let provider_index = self.providers.len();
                self.providers.push(Arc::new(provider));
                (catalog_index, provider_index)
            }
        };
        self.project_imports = Some(ProjectImportMount {
            store,
            target,
            catalog_index,
            provider_index,
        });
        let mut pending = self.pending_import_refresh.lock().expect("import refresh poisoned");
        pending.extend(changed);
        for id in removed {
            pending.remove(&id);
            self.mark_missing(id);
        }
        self.frame_demand.request_frame();
    }

    pub(super) fn track_import_load(&self, id: AssetId) -> Option<ImportLoadGuard> {
        self.project_imports.as_ref()?;
        self.active_import_loads
            .lock()
            .expect("active import loads poisoned")
            .insert(id);
        Some(ImportLoadGuard {
            id,
            active: self.active_import_loads.clone(),
            demand: self.frame_demand.clone(),
        })
    }

    pub(super) fn process_import_refreshes(&self) {
        if self.project_imports.is_none() {
            return;
        }
        let ready = {
            let active = self.active_import_loads.lock().expect("active import loads poisoned");
            // A fetch may have queued its dependency completion after this
            // tick drained the queue. Retire it before retrying its handle.
            if self.pending_rx.len() != 0 {
                return;
            }
            let completions = self.pending_completions.lock().expect("pending completions poisoned");
            let mut pending = self.pending_import_refresh.lock().expect("import refresh poisoned");
            let ready: Vec<_> = pending
                .iter()
                .copied()
                .filter(|id| !active.contains(id) && !completions.iter().any(|load| load.parent_id == *id))
                .collect();
            for id in &ready {
                pending.remove(id);
            }
            ready
        };
        // Retry failed dependencies before reloading their parents. A fetch from
        // the previous generation must finish before its shared handle is retried.
        let mut reload = Vec::new();
        for id in ready {
            let Some(handle) = self.handles.get(&id) else {
                continue;
            };
            match handle.state() {
                acacia_core::AssetState::Failed | acacia_core::AssetState::Missing => {
                    if let Some(starter) = self
                        .catalogs
                        .resolve_id(id)
                        .and_then(|entry| self.dependency_starter_for(entry).ok())
                    {
                        (starter.retry)(self, id);
                    }
                }
                acacia_core::AssetState::Loaded => reload.push(id),
                acacia_core::AssetState::Loading | acacia_core::AssetState::NotLoaded => {
                    self.pending_import_refresh
                        .lock()
                        .expect("import refresh poisoned")
                        .insert(id);
                }
            }
        }
        let reload = self.order_reloads_dependencies_first(reload);
        for id in reload {
            let deps = self.dependencies_of(id);
            let deferred = {
                let completions = self.pending_completions.lock().expect("pending completions poisoned");
                let mut pending = self.pending_import_refresh.lock().expect("import refresh poisoned");
                let dep_reloading = deps.iter().any(|dep| {
                    *dep != id && (completions.iter().any(|load| load.parent_id == *dep) || pending.contains(dep))
                });
                if dep_reloading {
                    pending.insert(id);
                }
                dep_reloading
            };
            if deferred {
                continue;
            }
            match self.fetch_raw_bytes(id) {
                Ok(bytes) => {
                    // perform_reload reports decoding failures as ReloadFailed.
                    let _ = self.perform_reload(id, &bytes);
                }
                Err(error) => {
                    self.push_event_sync(AssetEvent::ReloadFailed {
                        id,
                        error: Arc::new(error),
                    });
                }
            }
        }
    }

    fn order_reloads_dependencies_first(&self, mut reload: Vec<AssetId>) -> Vec<AssetId> {
        if reload.len() <= 1 {
            return reload;
        }
        let mut remaining: HashSet<AssetId> = reload.iter().copied().collect();
        let mut ordered = Vec::with_capacity(reload.len());
        while !remaining.is_empty() {
            let start = ordered.len();
            let mut progressed = false;
            reload.retain(|&id| {
                let ready = self
                    .dependencies_of(id)
                    .iter()
                    .all(|dep| *dep == id || !remaining.contains(dep));
                if ready {
                    ordered.push(id);
                    progressed = true;
                    false
                } else {
                    true
                }
            });
            for &id in &ordered[start..] {
                remaining.remove(&id);
            }
            if !progressed {
                ordered.extend(reload);
                break;
            }
        }
        ordered
    }

    pub fn has_pending_import_refreshes(&self) -> bool {
        let has_pending = !self
            .pending_import_refresh
            .lock()
            .expect("import refresh poisoned")
            .is_empty();
        has_pending
            || self
                .pending_completions
                .lock()
                .expect("pending completions poisoned")
                .iter()
                .any(|load| load.completion == PendingCompletion::Reload)
    }
}
