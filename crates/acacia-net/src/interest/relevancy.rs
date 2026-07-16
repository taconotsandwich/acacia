//! Per-entity network relevancy policy.
//!
//! `NetworkRelevancy` is attached (via the rules table or per-entity override)
//! to declare *which clients should receive updates* for a given entity.
//!
//! # Default distance-based relevancy
//!
//! When `NetworkRelevancy::Default` is used, the interest tracker checks the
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

pub type RelevancyPredicate = Arc<dyn Fn(&World, Entity, ConnectionId) -> bool + Send + Sync>;

/// Identifies a team. Opaque `u32` newtype; game code assigns the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TeamId(pub u32);

/// Per-entity network relevancy policy (spec §Interest, line 591).
///
/// Entities carry at most one `NetworkRelevancy` value (stored in the
/// [`RelevancyRules`] table, or directly via
/// [`RelevancyRules::set_entity_override`]). The absence of a rule implies
/// `NetworkRelevancy::Default`.
///
/// The `Custom` variant holds an `Arc<dyn Fn>` so it is cheap to clone into
/// the rules table and share across threads.
pub enum NetworkRelevancy {
    /// Spatial distance: entity is relevant when it falls within the client's
    /// `interest_radius` (see [`InterestConfig`]).
    Default,

    /// Always replicated to every client, regardless of distance.
    AlwaysRelevant,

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
    /// `Arc<dyn Fn>` is non-negotiable per spec §Interest.
    Custom(RelevancyPredicate),
}

impl Clone for NetworkRelevancy {
    fn clone(&self) -> Self {
        match self {
            Self::Default => Self::Default,
            Self::AlwaysRelevant => Self::AlwaysRelevant,
            Self::OwnerOnly => Self::OwnerOnly,
            Self::TeamOnly(t) => Self::TeamOnly(*t),
            Self::Custom(f) => Self::Custom(f.clone()),
        }
    }
}

impl std::fmt::Debug for NetworkRelevancy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Default => write!(f, "NetworkRelevancy::Default"),
            Self::AlwaysRelevant => write!(f, "NetworkRelevancy::AlwaysRelevant"),
            Self::OwnerOnly => write!(f, "NetworkRelevancy::OwnerOnly"),
            Self::TeamOnly(t) => write!(f, "NetworkRelevancy::TeamOnly({:?})", t),
            Self::Custom(_) => write!(f, "NetworkRelevancy::Custom(<fn>)"),
        }
    }
}
