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

use crate::replication::wire::ReplicatedTypeId;

/// Encodes a full snapshot of the component at the given pointer.
///
/// # Safety
/// `ptr` must point to a valid `T` matching the registered `rust_type_id`.
///
/// **W4.5 visibility widening:** the closure type is now `pub` (was
/// `pub(crate)`) so sibling modules — notably the interest module's
/// `SpawnMessage::payload` filling path — can dump full component state
/// for an entity via [`ReplicationRegistry::dump_full`].
pub type EncodeFullFn = Arc<dyn Fn(*const u8) -> Vec<u8> + Send + Sync>;

/// Encodes a delta of `current` against `baseline_bytes` (the receiver's last
/// applied full state). Returns `Some(payload)` when at least one field
/// changed, `None` when the value is bit-equal to the baseline.
///
/// # Safety
/// `current` must point to a valid `T`. `baseline_bytes` must be a previous
/// output of `encode_full` for the same `T` or empty (meaning "no baseline").
pub(crate) type EncodeDeltaFn = Arc<dyn Fn(*const u8, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

/// Decode an incoming `full == true` payload into a fresh `T`, registering
/// the corresponding component on `world` for `entity`.
///
/// Returns `Err` with a human-readable message on decode/apply failure.
pub(crate) type ApplyFullFn =
    Arc<dyn Fn(&mut acacia_ecs::World, Entity, &[u8]) -> Result<(), String> + Send + Sync>;

/// Apply a field-mask delta to the existing component on `world`. If the
/// component is missing, returns `Err` (the server should have sent a full
/// snapshot first).
pub(crate) type ApplyDeltaFn =
    Arc<dyn Fn(&mut acacia_ecs::World, Entity, &[u8]) -> Result<(), String> + Send + Sync>;

/// Per-registered-type metadata.
pub struct ReplicatedTypeRecord {
    pub wire_id: ReplicatedTypeId,
    pub rust_type_id: ComponentTypeId,
    pub type_name: &'static str,
    /// Encode a full bincode snapshot of a `T` given a raw column pointer.
    ///
    /// **W4.5 visibility widening:** now `pub` (was `pub(crate)`) so
    /// sibling modules can invoke it via
    /// [`ReplicationRegistry::dump_full`].
    pub encode_full: EncodeFullFn,
    /// Encode a field-mask delta of a `T` vs an existing baseline byte blob.
    pub(crate) encode_delta: EncodeDeltaFn,
    /// Apply an incoming full snapshot (server -> client first observation).
    pub(crate) apply_full: ApplyFullFn,
    /// Apply an incoming field-mask delta to an existing component.
    pub(crate) apply_delta: ApplyDeltaFn,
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

    /// Dump full bincode snapshots of every registered component on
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
    pub fn dump_full(
        &self,
        world: &acacia_ecs::World,
        entity: acacia_core::Entity,
    ) -> Vec<(ReplicatedTypeId, Vec<u8>)> {
        if !world.is_alive(entity) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for tid in &self.order {
            let rec = match self.by_rust.get(tid) {
                Some(r) => r,
                None => continue,
            };
            // Resolve the component pointer for this entity, if present.
            // `iter_component_by_id` is the only `&self` accessor today.
            for (e, ptr) in world.iter_component_by_id(*tid) {
                if e == entity {
                    let bytes = (rec.encode_full)(ptr);
                    out.push((rec.wire_id, bytes));
                    break;
                }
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
