use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;

use crate::catalog::GroupId;
use crate::error::AssetError;
use crate::eviction::PriorityTier;
use crate::group_handle::GroupHandle;
use crate::handle::UntypedHandle;

use super::{AssetEvent, AssetServer};

impl AssetServer {
    /// Allocation census, not process RSS or GPU memory. Weak records retain
    /// no payloads; old revisions disappear from the census after final release.
    pub fn resident_memory(&self) -> crate::ResidentMemorySnapshot {
        use crate::memory::ResidencyClass;
        let current: HashMap<_, _> = self
            .handles
            .snapshot()
            .into_iter()
            .filter_map(|(id, handle)| {
                let (address, readers) = handle.allocation_state()?;
                let class = if self.priority_for_eviction(id) == PriorityTier::Critical {
                    ResidencyClass::Pinned
                } else if handle.ref_count() > 0 || readers {
                    ResidencyClass::Referenced
                } else {
                    ResidencyClass::Unreferenced
                };
                Some(((id, address), class))
            })
            .collect();
        self.residency
            .snapshot(|id, address| current.get(&(id, address)).copied())
    }

    /// Footprint of the currently installed revision, if it has loaded.
    pub fn resident_footprint(&self, id: AssetId) -> Option<crate::ResidentFootprint> {
        let handle = self.handles.get(&id)?;
        let (address, _) = handle.allocation_state()?;
        self.residency.footprint_for(address)
    }

    /// Transition a handle to `AssetState::Missing`.
    ///
    /// Called when the source file for an asset is deleted. If the handle
    /// exists and was in a `Loaded` state, we first swap it from `Loaded`
    /// back to `Loading` (via the atomic CAS), then store `Missing`. If
    /// the handle was in any other non-loaded state, `set_missing` already
    /// handles it.
    pub fn mark_missing(&self, asset_id: AssetId) {
        if let Some(handle) = self.handles.get(&asset_id) {
            // erased_set_missing transitions from any state to Missing.
            handle.erased_set_missing();
            self.report_failure_once(asset_id, None);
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
        let removed = self.handles.remove(&asset_id);
        if removed {
            self.eviction_pool
                .lock()
                .expect("eviction_pool lock poisoned")
                .remove(asset_id);
            self.load_records.remove(&asset_id);
            self.discovered_dependencies.remove(&asset_id);
            self.reported_failures
                .lock()
                .expect("asset diagnostics lock poisoned")
                .remove(&asset_id);
            self.priorities.remove(&asset_id);
            self.push_event_sync(AssetEvent::Removed { id: asset_id });
        }
        removed
    }

    /// Queue a hot-reload request. The hot_reload_system will process it.
    #[cfg(feature = "hot-reload")]
    pub fn request_reload(&self, asset_id: AssetId, new_bytes: Vec<u8>) {
        self.reload_tx
            .send(crate::hot_reload::HotReloadRequest { asset_id, new_bytes });
    }

    /// Drain pending reload requests (called by hot_reload_system).
    #[cfg(feature = "hot-reload")]
    pub fn drain_reload_requests(&self) -> Vec<crate::hot_reload::HotReloadRequest> {
        let mut reloads = Vec::with_capacity(self.reload_rx.len());
        while let Some(reload) = self.reload_rx.try_recv() {
            reloads.push(reload);
        }
        reloads
    }

    /// Set the eviction priority for an asset.
    pub fn set_priority(&self, id: AssetId, tier: PriorityTier) {
        self.priorities.insert(id, tier);
    }

    /// Get the eviction priority for an asset. Returns `Normal` if not set.
    pub fn priority(&self, id: AssetId) -> PriorityTier {
        self.priorities.get(&id).unwrap_or(PriorityTier::Normal)
    }

    /// Refresh only reclaimable, currently installed allocations. An asset
    /// that a loading or loaded asset depends on is not reclaimable until its
    /// last dependent is gone, so a chain unloads from the top down.
    pub fn update_eviction_pool(&self) {
        let mut pool = self.eviction_pool.lock().expect("eviction_pool lock poisoned");
        let handles = self.handles.snapshot();
        let needed = self.needed_dependencies(&handles);
        let mut eligible = HashSet::new();
        for (id, handle) in handles {
            let priority = self.priority_for_eviction(id);
            let readers = handle.allocation_state().is_some_and(|(_, readers)| readers);
            if handle.ref_count() == 0
                && !readers
                && priority != PriorityTier::Critical
                && handle.state() == acacia_core::AssetState::Loaded
                && !needed.contains(&id)
            {
                let size = self.resident_footprint(id).map_or(0, crate::ResidentFootprint::bytes);
                pool.refresh(id, size, priority);
                eligible.insert(id);
            }
        }
        pool.retain(|id| eligible.contains(&id));
    }

    /// Every dependency of an asset that is loading or loaded among `handles`.
    fn needed_dependencies(&self, handles: &[(AssetId, UntypedHandle)]) -> HashSet<AssetId> {
        handles
            .iter()
            .filter(|(_, handle)| {
                matches!(
                    handle.state(),
                    acacia_core::AssetState::Loading | acacia_core::AssetState::Loaded
                )
            })
            .flat_map(|(id, _)| self.dependencies_of(*id))
            .collect()
    }

    /// Run eviction against the reclaimable cache budget. Payload readers
    /// remain valid; stale pool entries are rechecked under the registry lock.
    /// Evicting an asset can free its dependencies, so the pool is refreshed
    /// and drained again until the budget holds or a round frees nothing.
    pub fn run_eviction(&self, unreferenced_pool_budget_bytes: u64) -> Vec<AssetId> {
        self.update_eviction_pool();
        self.evict_from_refreshed_pool(unreferenced_pool_budget_bytes)
    }

    /// [`run_eviction`](Self::run_eviction) on a pool that was just refreshed.
    fn evict_from_refreshed_pool(&self, budget_bytes: u64) -> Vec<AssetId> {
        let mut evicted = Vec::new();
        while self.eviction_pool_bytes() > budget_bytes {
            let before = evicted.len();
            self.drain_eviction_pool(budget_bytes, &mut evicted);
            if evicted.len() == before {
                break;
            }
            self.update_eviction_pool();
        }
        evicted
    }

    /// Evict pool candidates, appending them to `evicted`, until the pool is
    /// within `budget_bytes` or empty.
    fn drain_eviction_pool(&self, budget_bytes: u64, evicted: &mut Vec<AssetId>) {
        let mut pool = self.eviction_pool.lock().expect("eviction_pool lock poisoned");
        while pool.total_bytes() > budget_bytes {
            let Some(id) = pool.pop_candidate() else {
                break;
            };
            let removed = self.handles.remove_if(&id, |handle| {
                handle.ref_count() == 0
                    && handle.state() == acacia_core::AssetState::Loaded
                    && !handle.allocation_state().is_some_and(|(_, readers)| readers)
                    && self.priority_for_eviction(id) != PriorityTier::Critical
            });
            if removed {
                self.load_records.remove(&id);
                self.discovered_dependencies.remove(&id);
                self.priorities.remove(&id);
                self.push_event_sync(AssetEvent::Unloaded { id });
                evicted.push(id);
            }
        }
    }

    /// Enforce the total resident budget independently of the cache limit.
    /// Reports pressure that cannot be reclaimed without invalidating readers.
    pub fn enforce_memory_budget(&self, config: &crate::AssetMemoryConfig) -> Option<crate::MemoryPressureEvent> {
        self.update_eviction_pool();
        let total_budget = u64::from(config.budget_mb) * 1024 * 1024;
        let cache_budget = u64::from(config.unreferenced_pool_mb) * 1024 * 1024;
        let excess = if total_budget == 0 {
            0
        } else {
            self.resident_memory().total_bytes().saturating_sub(total_budget)
        };
        let target = self.eviction_pool_bytes().saturating_sub(excess).min(cache_budget);
        self.evict_from_refreshed_pool(target);
        let usage = self.resident_memory().total_bytes();
        (total_budget > 0 && usage > total_budget).then_some(crate::MemoryPressureEvent {
            current_usage_bytes: usage,
            budget_bytes: total_budget,
            overshoot_bytes: usage.saturating_sub(total_budget),
        })
    }

    /// Total bytes in the unreferenced eviction pool.
    pub fn eviction_pool_bytes(&self) -> u64 {
        let pool = self.eviction_pool.lock().expect("eviction_pool lock poisoned");
        pool.total_bytes()
    }

    fn priority_for_eviction(&self, id: AssetId) -> PriorityTier {
        // Check explicit override first.
        if let Some(tier) = self.priorities.get(&id) {
            return tier;
        }
        // Check if the content group is always_loaded -> Critical.
        if let Some(entry) = self.catalogs.resolve_id(id)
            && let Some(group) = self.catalogs.group_descriptor(entry.content_group)
            && group.always_loaded
        {
            return PriorityTier::Critical;
        }
        PriorityTier::Normal
    }

    /// Load all assets matching a catalog label. Returns a `GroupHandle`
    /// that tracks the progress of the entire batch.
    pub fn load_label(&self, label: &str) -> GroupHandle {
        let entries = self.catalogs.resolve_label(label);
        let mut handles: Vec<(AssetId, UntypedHandle)> = Vec::new();
        for entry in entries
            .into_iter()
            .filter(|entry| !self.drops_asset_type(&entry.type_name))
        {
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
            .filter(|entry| entry.content_group == group_id && !self.drops_asset_type(&entry.type_name))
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
            .filter(|entry| !self.drops_asset_type(&entry.type_name))
            .ok_or_else(|| AssetError::NotFound(format!("key not found: {key}")))?;
        let id = entry.asset_id;

        if let Some(existing) = self.handles.get(&id) {
            let starter = self.dependency_starter_for(entry)?;
            if existing.asset_type_id() != starter.rust_type_id {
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
            if existing.state() == acacia_core::AssetState::Missing {
                return Err(AssetError::NotFound(format!("asset {id} is missing")));
            }
            return Ok(existing.clone());
        }

        self.load_dependency(id)?;

        self.handles
            .get(&id)
            .ok_or_else(|| AssetError::NoLoader(format!("no loader for key: {key}")))
    }

    /// Load an asset by ID in a type-erased manner. Uses the catalog entry's
    /// type metadata or key extension to select the registered loader.
    pub fn load_by_id_untyped(&self, id: AssetId) -> Result<UntypedHandle, AssetError> {
        let entry = self
            .catalogs
            .resolve_id(id)
            .filter(|entry| !self.drops_asset_type(&entry.type_name))
            .ok_or_else(|| AssetError::NotFound(format!("asset id not found: {id}")))?;

        if let Some(existing) = self.handles.get(&id) {
            let starter = self.dependency_starter_for(entry)?;
            if existing.asset_type_id() != starter.rust_type_id {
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
            if existing.state() == acacia_core::AssetState::Missing {
                return Err(AssetError::NotFound(format!("asset {id} is missing")));
            }
            return Ok(existing.clone());
        }

        self.load_dependency(id)?;

        self.handles
            .get(&id)
            .ok_or_else(|| AssetError::NoLoader(format!("no loader for asset id: {id}")))
    }

    /// Get an untyped handle for an asset by its ID, if one exists.
    pub fn get_untyped_handle(&self, id: AssetId) -> Option<UntypedHandle> {
        self.handles.get(&id)
    }

    /// Release all cached handles matching a catalog label.
    ///
    /// For each matching asset that is currently cached and not still loading:
    /// - Removes the server's internal handle reference
    /// - Removes its cache bookkeeping; external readers retain their allocation.
    ///
    /// Handles held by external code (C#, systems) remain valid. The assets
    /// remain accounted as retained allocations. In-flight loads (state `Loading`) are not
    /// affected and will complete normally.
    ///
    /// Returns the number of assets unloaded.
    pub fn unload_label(&self, label: &str) -> usize {
        let entries = self.catalogs.resolve_label(label);
        let mut count = 0;

        for entry in entries {
            let id = entry.asset_id;

            let handle = match self.handles.get(&id) {
                Some(h) => h,
                None => continue,
            };

            // Skip assets that are still loading -- let them complete normally.
            if handle.state() == acacia_core::AssetState::Loading {
                continue;
            }

            self.release(id);

            count += 1;
        }

        count
    }

    /// Snapshot live handle states, eviction-pool cache stats, and resident memory.
    pub fn inspection_snapshot(
        &self,
        config: Option<&crate::AssetMemoryConfig>,
    ) -> crate::inspection::LoaderInspection {
        let mut not_loaded = 0u64;
        let mut loading = 0u64;
        let mut loaded = 0u64;
        let mut failed = 0u64;
        let mut missing = 0u64;
        let handles = self.handles.snapshot();
        for (_, handle) in &handles {
            match handle.state() {
                acacia_core::AssetState::NotLoaded => not_loaded += 1,
                acacia_core::AssetState::Loading => loading += 1,
                acacia_core::AssetState::Loaded => loaded += 1,
                acacia_core::AssetState::Failed => failed += 1,
                acacia_core::AssetState::Missing => missing += 1,
                _ => {}
            }
        }
        let (cached_unreferenced, eviction_pool_bytes) = {
            let pool = self
                .eviction_pool
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (pool.len() as u64, pool.total_bytes())
        };
        let memory = self.resident_memory();
        crate::inspection::LoaderInspection {
            total_handles: handles.len() as u64,
            not_loaded,
            loading,
            loaded,
            failed,
            missing,
            cached_unreferenced,
            eviction_pool_bytes,
            resident_total_bytes: memory.total_bytes(),
            referenced_bytes: memory.referenced.bytes(),
            referenced_allocations: memory.referenced.allocations,
            unreferenced_bytes: memory.unreferenced.bytes(),
            unreferenced_allocations: memory.unreferenced.allocations,
            pinned_bytes: memory.pinned.bytes(),
            pinned_allocations: memory.pinned.allocations,
            retained_revisions_bytes: memory.retained_revisions.bytes(),
            retained_revisions_allocations: memory.retained_revisions.allocations,
            unknown_allocations: memory.unknown_allocations(),
            budget_mb: config.map_or(0, |cfg| cfg.budget_mb),
            unreferenced_pool_mb: config.map_or(0, |cfg| cfg.unreferenced_pool_mb),
        }
    }
}
