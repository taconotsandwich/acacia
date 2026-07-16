use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::ChangeReader;

use crate::replication::wire::ReplicatedTypeId;

#[derive(Default)]
pub struct ReplicationState {
    pub(super) by_key: HashMap<(Entity, ComponentTypeId), CacheEntry>,
    pub(super) by_entity: HashMap<Entity, HashSet<ComponentTypeId>>,
    /// Number of changed-row `encode_full` calls. Used by integration tests
    /// to assert that unchanged membership is not rebuilt.
    pub(super) miss_count: usize,
}

pub(super) struct CacheEntry {
    pub(super) bytes: Arc<[u8]>,
    /// Wire-id this entity's component encoded as.
    pub(super) wire_id: ReplicatedTypeId,
}

impl ReplicationState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of cached entries. Useful in tests.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether the cache contains no encoded component snapshots.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// Drop the cache entry for `(entity, type)`.
    pub fn invalidate(&mut self, key: (Entity, ComponentTypeId)) {
        if self.by_key.remove(&key).is_none() {
            return;
        }
        if let Some(components) = self.by_entity.get_mut(&key.0) {
            components.remove(&key.1);
            if components.is_empty() {
                self.by_entity.remove(&key.0);
            }
        }
    }

    pub(super) fn insert(&mut self, key: (Entity, ComponentTypeId), entry: CacheEntry) {
        self.by_key.insert(key, entry);
        self.by_entity.entry(key.0).or_default().insert(key.1);
        self.miss_count = self.miss_count.saturating_add(1);
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.by_key.keys().copied()
    }

    #[cfg(feature = "interest")]
    pub(super) fn keys_for_entity(
        &self,
        entity: Entity,
    ) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.by_entity
            .get(&entity)
            .into_iter()
            .flatten()
            .copied()
            .map(move |component| (entity, component))
    }

    #[cfg(test)]
    pub(super) fn retain_membership(
        &mut self,
        membership: &HashSet<(Entity, ComponentTypeId)>,
    ) -> usize {
        let removed: Vec<_> = self
            .by_key
            .keys()
            .filter(|key| !membership.contains(key))
            .copied()
            .collect();
        let count = removed.len();
        for key in removed {
            self.invalidate(key);
        }
        count
    }

    /// W10 #6: total number of `encode_full` calls observed by
    /// `net_sync_server` since the state was created.
    /// Public for use by integration tests in `tests/replication.rs`;
    /// production code reads only [`Self::len`] / [`Self::invalidate`].
    pub fn miss_count(&self) -> usize {
        self.miss_count
    }
}

impl Resource for ReplicationState {}

pub type EncodeFullCache = ReplicationState;

#[derive(Debug, Clone, Copy)]
pub struct ReplicationBudgets {
    pub max_pending_entries_per_connection: usize,
    pub max_pending_snapshot_bytes_per_connection: usize,
    pub max_candidates_per_connection_per_tick: usize,
    pub max_entries_per_message: usize,
    pub max_frame_bytes_per_message: usize,
}

impl Default for ReplicationBudgets {
    fn default() -> Self {
        Self {
            max_pending_entries_per_connection: crate::replication::acks::MAX_PENDING_PER_CONN,
            max_pending_snapshot_bytes_per_connection:
                crate::replication::acks::MAX_PENDING_BYTES_PER_CONN,
            max_candidates_per_connection_per_tick: crate::replication::acks::MAX_PENDING_PER_CONN,
            max_entries_per_message: crate::replication::acks::MAX_PENDING_PER_CONN,
            max_frame_bytes_per_message: crate::core::codec::MAX_FRAME_BYTES,
        }
    }
}

impl Resource for ReplicationBudgets {}

#[derive(Default)]
pub(crate) struct ReplicationRemovals {
    keys: HashSet<(Entity, ComponentTypeId)>,
}

impl ReplicationRemovals {
    pub(crate) fn record(&mut self, entity: Entity, component: ComponentTypeId) {
        self.keys.insert((entity, component));
    }

    pub(super) fn drain(&mut self) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.keys.drain()
    }
}

impl Resource for ReplicationRemovals {}

/// Persistent reader for replication's independent view of ECS changes.
pub struct ReplicationChangeReader(pub ChangeReader);

impl Resource for ReplicationChangeReader {}
