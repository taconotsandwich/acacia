//! Per-entity network visibility policy.
//!
//! `NetworkVisibility` is attached (via the rules table or per-entity override)
//! to declare *which clients should receive updates* for a given entity.
//!
//! # Spatial distance-based visibility
//!
//! When `NetworkVisibility::Spatial` is used, the interest tracker checks the
//! entity's position against each client's view origin (via the spatial grid)
//! and applies the configured `interest_radius`.
//!
//! # Custom predicates
//!
//! The `Custom(Arc<dyn Fn(...)>)` variant lets game code install arbitrary
//! logic (e.g., "behind wall", "same team", "owns this entity"). The closure
//! receives a read-only `&World` reference plus the entity and connection IDs.
//!
//! ## Contract with the replication module
//!
//! The interest tracker determines *membership* (is entity E in client C's
//! set?). The replication module owns *what data* to send on membership
//! transitions. The contract is:
//!
//! 1. Tracker detects entry  → enqueues `SpawnMessage { entity }`.
//! 2. Tracker detects exit   → enqueues `DespawnMessage { entity }`.
//! 3. Replication reads the queues and attaches the per-entity replicated
//!    state payload to each `SpawnMessage`.
//!
//! In W4, `SpawnMessage` carries an empty `payload` field. The replication
//! module will replace it with serialized component state once
//! `ReplicatedState::dump(entity, world) -> Vec<u8>` is stabilised.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::core::net::ConnectionId;

pub type VisibilityPredicate = Arc<dyn Fn(&World, Entity, ConnectionId) -> bool + Send + Sync>;

/// Identifies a team. Opaque `u32` newtype; game code assigns the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TeamId(pub u32);

/// Per-entity network visibility policy.
///
/// Entities carry at most one `NetworkVisibility` value (stored in the
/// [`RelevancyRules`] table, or directly via
/// [`RelevancyRules::set_entity_override`]). The absence of a rule implies
/// `NetworkVisibility::Spatial`.
///
/// The `Custom` variant holds an `Arc<dyn Fn>` so it is cheap to clone into
/// the rules table and share across threads.
pub enum NetworkVisibility {
    /// Spatial distance: entity is relevant when it falls within the client's
    /// `interest_radius` (see [`InterestConfig`]).
    Spatial,

    /// Always replicated to every client, regardless of distance.
    Always,

    /// Only the owning connection receives this entity.
    ///
    /// The owner is identified by `ConnectionId`. Game code must also register
    /// the owner mapping in [`RelevancyRules::set_owner`].
    OwnerOnly,

    /// Only connections that are members of `team` receive this entity.
    TeamOnly(TeamId),

    /// Arbitrary predicate. Returns `true` when entity `e` should be in
    /// connection `c`'s relevancy set.
    ///
    /// The closure receives a shared read-only `&World` reference; it must not
    /// modify world state and must be `Send + Sync` (may be called from a
    /// LateUpdate system).
    ///
    /// `Arc<dyn Fn>` is non-negotiable.
    Custom(VisibilityPredicate),
}

impl Clone for NetworkVisibility {
    fn clone(&self) -> Self {
        match self {
            Self::Spatial => Self::Spatial,
            Self::Always => Self::Always,
            Self::OwnerOnly => Self::OwnerOnly,
            Self::TeamOnly(t) => Self::TeamOnly(*t),
            Self::Custom(f) => Self::Custom(f.clone()),
        }
    }
}

impl std::fmt::Debug for NetworkVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spatial => write!(f, "NetworkVisibility::Spatial"),
            Self::Always => write!(f, "NetworkVisibility::Always"),
            Self::OwnerOnly => write!(f, "NetworkVisibility::OwnerOnly"),
            Self::TeamOnly(t) => write!(f, "NetworkVisibility::TeamOnly({:?})", t),
            Self::Custom(_) => write!(f, "NetworkVisibility::Custom(<fn>)"),
        }
    }
}
