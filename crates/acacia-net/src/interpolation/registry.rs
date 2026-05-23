//! Type-erased registry of interpolated component types.
//!
//! The replication module ships its own [`ReplicationRegistry`], which
//! owns *apply* functions that snap the component on the receiver. The
//! interpolation module deliberately maintains a separate registry of
//! the subset of replicated types that are *also* `Interpolated`,
//! holding closures that:
//!
//! 1. Decode an incoming bincode payload into the concrete `T`.
//! 2. Push the decoded value into the per-type `SnapshotBuffer<T>`
//!    resource on the world.
//! 3. Read back the smoothed `T` and write it onto the entity's
//!    component slot at sample time.
//!
//! This separation lets the replication module remain unaware of
//! interpolation, and lets a component opt in to smoothing without
//! changing its `Replicated` derive output.
//!
//! ## Why bincode-only decode
//!
//! `Replicated::encode_full` produces a bincode blob. The interpolation
//! ingest only consumes `full == true` entries today; field-mask deltas
//! (`full == false`) are skipped — applying a partial delta to a
//! buffer entry would require knowing the previous full value, which
//! couples interpolation to the replication baseline state. The
//! conservative default is "snap on partial delta" (i.e. let the
//! replication apply path write directly), with interpolation kicking
//! in on the next full snapshot. End-to-end smoothness is still
//! achievable because the server sends a full snapshot every N ticks
//! to recover dropped acks (see `replication::acks`).
//!
//! A W5+ polish item is to teach the registry to apply a delta by
//! reading the current component value, applying the delta in place,
//! and pushing the result. This is straightforward but adds an extra
//! component-read per entry, so it is deferred until we measure it
//! matters.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Entity, Resource};

use crate::replication::wire::ReplicatedTypeId;

/// Decode an inbound `full == true` bincode payload and push it into
/// the per-type [`SnapshotBuffer<T>`](crate::interpolation::SnapshotBuffer)
/// resource on the world.
///
/// # Safety
/// `world` must contain a `Res<SnapshotBuffer<T>>` matching the type
/// the closure was built for. The plugin builder enforces this by
/// inserting the resource at the same time it registers the closure.
pub type IngestFullFn =
    Arc<dyn Fn(&mut acacia_ecs::World, Entity, u32, &[u8]) -> Result<(), String> + Send + Sync>;

/// Iterate every entity in this type's [`SnapshotBuffer<T>`], sample
/// the smoothed value at `(render_tick, extrapolation_cap)`, and
/// write it onto each entity's component slot.
///
/// Returns the number of entities successfully written. The closure
/// silently skips entities that are not alive on the receiving world
/// (the buffer can outlive a despawn until manual cleanup).
pub type ApplySampleFn = Arc<dyn Fn(&mut acacia_ecs::World, u32, u32) -> usize + Send + Sync>;

/// Drop the per-entity entry from this type's snapshot buffer. Called
/// by the despawn / disconnect cleanup paths.
pub type ForgetEntityFn = Arc<dyn Fn(&mut acacia_ecs::World, Entity) + Send + Sync>;

/// Per-registered-type metadata.
pub struct InterpolatedTypeRecord {
    pub wire_id: ReplicatedTypeId,
    pub type_name: &'static str,
    pub ingest_full: IngestFullFn,
    pub apply_sample: ApplySampleFn,
    pub forget_entity: ForgetEntityFn,
}

/// All interpolated component types declared by the app. Populated at
/// plugin construction; immutable thereafter.
pub struct InterpolationRegistry {
    by_wire: HashMap<ReplicatedTypeId, Arc<InterpolatedTypeRecord>>,
    /// Stable iteration order so the apply pass behaves deterministically.
    order: Vec<ReplicatedTypeId>,
}

impl InterpolationRegistry {
    pub(crate) fn new() -> Self {
        Self {
            by_wire: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub(crate) fn insert(&mut self, rec: InterpolatedTypeRecord) {
        if self.by_wire.contains_key(&rec.wire_id) {
            return;
        }
        let arc = Arc::new(rec);
        self.order.push(arc.wire_id);
        self.by_wire.insert(arc.wire_id, arc);
    }

    /// Look up a type record by wire id.
    pub fn by_wire(&self, id: ReplicatedTypeId) -> Option<&Arc<InterpolatedTypeRecord>> {
        self.by_wire.get(&id)
    }

    /// Iterate registered types in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<InterpolatedTypeRecord>> {
        self.order.iter().filter_map(move |id| self.by_wire.get(id))
    }

    /// Number of registered types.
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// True when no types are registered (the plugin will then be a no-op).
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

impl Default for InterpolationRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for InterpolationRegistry {}
