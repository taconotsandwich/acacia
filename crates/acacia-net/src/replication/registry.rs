//! Type-erased registry of replicated component types.
//!
//! Each `#[derive(Replicated)] Component` registers a `ReplicatedTypeRecord`
//! that the `net_sync` system uses to (a) read the component from a row, (b)
//! diff against the baseline, and (c) apply incoming deltas on the receiver.
//!
//! Functions are stored as `fn`/`Arc<dyn Fn>` pointers so the registry itself
//! is not generic over `T`. This lets `NetSync` iterate registered types
//! dynamically.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::World;

use crate::replication::wire::ReplicatedTypeId;

/// Appends a full snapshot of the registered component on `entity` to `out`.
/// Returns `false` when the component is missing and `true` after encoding.
///
/// **W4.5 visibility widening:** the closure type is now `pub` (was
/// `pub(crate)`) so sibling modules — notably the interest module's
/// `SpawnMessage::payload` filling path — can dump full component state
/// for an entity via [`ReplicationRegistry::dump_full`].
pub type EncodeFullFn = Arc<dyn Fn(&World, Entity, &mut Vec<u8>) -> bool + Send + Sync>;

/// Encodes a delta of the registered component on `entity` against
/// `baseline_bytes`. Returns `None` when the component is missing, the
/// baseline cannot be decoded, or the value is unchanged.
pub(crate) type EncodeDeltaFn = Arc<dyn Fn(&World, Entity, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

pub(crate) type PreparedComponentApply = Box<dyn FnOnce(&mut World, Entity) + Send>;

pub(crate) type PrepareFullFn =
    Arc<dyn Fn(&[u8]) -> Result<PreparedComponentApply, String> + Send + Sync>;

pub(crate) type PrepareDeltaFn =
    Arc<dyn Fn(&World, Entity, &[u8]) -> Result<PreparedComponentApply, String> + Send + Sync>;

/// Per-registered-type metadata.
pub struct ReplicatedTypeRecord {
    pub wire_id: ReplicatedTypeId,
    pub rust_type_id: ComponentTypeId,
    pub type_name: &'static str,
    /// Encode a full postcard snapshot of a `T` on an entity.
    ///
    /// **W4.5 visibility widening:** now `pub` (was `pub(crate)`) so
    /// sibling modules can invoke it via
    /// [`ReplicationRegistry::dump_full`].
    pub encode_full: EncodeFullFn,
    /// Encode a field-mask delta of a `T` vs an existing baseline byte blob.
    pub(crate) encode_delta: EncodeDeltaFn,
    pub(crate) prepare_full: PrepareFullFn,
    pub(crate) prepare_delta: PrepareDeltaFn,
}

/// Global registry: list of all replicated component types declared by the
/// app. Populated at plugin construction; not mutated thereafter.
pub struct ReplicationRegistry {
    by_rust: HashMap<ComponentTypeId, Arc<ReplicatedTypeRecord>>,
    by_wire: HashMap<ReplicatedTypeId, Arc<ReplicatedTypeRecord>>,
    /// Stable iteration order for `net_sync` (HashMap iteration is not
    /// deterministic between processes; tests assert per-type behaviour but
    /// the order matters for snapshot tests).
    order: Vec<ComponentTypeId>,
}

impl ReplicationRegistry {
    pub(crate) fn new() -> Self {
        Self {
            by_rust: HashMap::new(),
            by_wire: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub(crate) fn insert(&mut self, rec: ReplicatedTypeRecord) {
        let arc = Arc::new(rec);
        if self.by_rust.contains_key(&arc.rust_type_id) {
            return;
        }
        self.order.push(arc.rust_type_id);
        self.by_wire.insert(arc.wire_id, arc.clone());
        self.by_rust.insert(arc.rust_type_id, arc);
    }

    pub fn by_rust(&self, id: ComponentTypeId) -> Option<&Arc<ReplicatedTypeRecord>> {
        self.by_rust.get(&id)
    }

    pub fn by_wire(&self, id: ReplicatedTypeId) -> Option<&Arc<ReplicatedTypeRecord>> {
        self.by_wire.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<ReplicatedTypeRecord>> {
        self.order
            .iter()
            .filter_map(move |tid| self.by_rust.get(tid))
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Dump full postcard snapshots of every registered component on
    /// `entity`, in registration order. Returns `(ReplicatedTypeId,
    /// payload)` pairs ready for inclusion in a `DeltaEntry` (with
    /// `full = true`) or in a `SpawnMessage::payload`.
    ///
    /// Used by the interest module to populate spawn payloads at the
    /// instant an entity becomes relevant to a client. The interest
    /// tracker calls this from its `update` exclusive system (or game
    /// code can call it directly).
    ///
    /// Returns an empty `Vec` when no registered component is present on
    /// the entity (or when the entity is not alive).
    pub fn dump_full(&self, world: &World, entity: Entity) -> Vec<(ReplicatedTypeId, Vec<u8>)> {
        if !world.is_alive(entity) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for tid in &self.order {
            let rec = match self.by_rust.get(tid) {
                Some(r) => r,
                None => continue,
            };
            let mut bytes = Vec::new();
            if (rec.encode_full)(world, entity, &mut bytes) {
                out.push((rec.wire_id, bytes));
            }
        }
        out
    }
}

impl Default for ReplicationRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ReplicationRegistry {}
