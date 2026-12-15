//! Type-erased registry of interpolated component types.
//!
//! The replication module ships its own [`ReplicationRegistry`], which
//! owns *apply* functions that snap the component on the receiver. The
//! interpolation module deliberately maintains a separate registry of
//! the subset of replicated types that are *also* `Interpolated`,
//! holding closures that:
//!
//! 1. Decode an incoming postcard payload into the concrete `T`.
//! 2. Push the decoded value into the per-type `SnapshotBuffer<T>`
//!    resource on the world.
//! 3. Read back the smoothed `T` for standalone interpolation apply or
//!    render-time sampling.
//!
//! This separation lets the replication module remain unaware of
//! interpolation, and lets a component opt in to smoothing without
//! changing its `Replicated` derive output.
//!
//! For full snapshots, interpolation decodes the payload directly. For delta
//! entries, replication has already applied the payload to the ECS component by
//! the time interpolation runs, so interpolation reads the current component
//! value and pushes that as the snapshot for the delta tick.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Entity, Resource};

use crate::core::codec::ReplicationCodecError;
use crate::replication::wire::ReplicatedTypeId;

/// Error returned when ingesting a snapshot into an interpolation buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpolationIngestError {
    Decode {
        type_name: &'static str,
        source: ReplicationCodecError,
    },
    MissingSnapshotBuffer {
        type_name: &'static str,
    },
    MissingComponent {
        type_name: &'static str,
        entity: Entity,
    },
}

impl std::fmt::Display for InterpolationIngestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode { type_name, source } => write!(f, "interpolation ingest_full({type_name}): {source}"),
            Self::MissingSnapshotBuffer { type_name } => {
                write!(f, "interpolation ingest({type_name}): SnapshotBuffer not installed")
            }
            Self::MissingComponent { type_name, entity } => {
                write!(
                    f,
                    "interpolation ingest_current({type_name}): {entity:?} has no component"
                )
            }
        }
    }
}

impl std::error::Error for InterpolationIngestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode { source, .. } => Some(source),
            Self::MissingSnapshotBuffer { .. } | Self::MissingComponent { .. } => None,
        }
    }
}

/// Decode an inbound `full == true` postcard payload and push it into
/// the per-type [`SnapshotBuffer<T>`](crate::interpolation::SnapshotBuffer)
/// resource on the world.
///
/// # Safety
/// `world` must contain a `Res<SnapshotBuffer<T>>` matching the type
/// the closure was built for. The plugin builder enforces this by
/// inserting the resource at the same time it registers the closure.
pub type IngestFullFn =
    Arc<dyn Fn(&mut acacia_ecs::World, Entity, u32, &[u8]) -> Result<(), InterpolationIngestError> + Send + Sync>;

/// Read the current component value after replication has applied a delta and
/// push it into the per-type snapshot buffer.
pub type IngestCurrentFn =
    Arc<dyn Fn(&mut acacia_ecs::World, Entity, u32) -> Result<(), InterpolationIngestError> + Send + Sync>;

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
    pub ingest_current: IngestCurrentFn,
    pub apply_sample: ApplySampleFn,
    pub forget_snapshot: ForgetEntityFn,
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
