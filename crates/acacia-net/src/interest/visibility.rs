//! Per-entity network visibility policy.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::core::net::ConnectionId;

pub type VisibilityPredicate = Arc<dyn Fn(&World, Entity, ConnectionId) -> bool + Send + Sync>;

/// Identifies a team. Opaque `u32` newtype; game code assigns the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TeamId(pub u32);

/// Script-facing per-entity network visibility policy.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NetworkVisibility {
    /// Spatial distance: entity is relevant when it falls within the client's
    /// `interest_radius`.
    Spatial = 0,
    /// Always replicated to every client, regardless of distance.
    Always = 1,
    /// Only the owning connection receives this entity.
    OwnerOnly = 2,
}

/// Engine-level per-entity network visibility policy including team and custom
/// world-predicate rules.
pub enum InterestVisibility {
    Spatial,
    Always,
    OwnerOnly,
    TeamOnly(TeamId),
    Custom(VisibilityPredicate),
}

impl From<NetworkVisibility> for InterestVisibility {
    fn from(value: NetworkVisibility) -> Self {
        match value {
            NetworkVisibility::Spatial => Self::Spatial,
            NetworkVisibility::Always => Self::Always,
            NetworkVisibility::OwnerOnly => Self::OwnerOnly,
        }
    }
}

impl Clone for InterestVisibility {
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

impl std::fmt::Debug for InterestVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spatial => write!(f, "InterestVisibility::Spatial"),
            Self::Always => write!(f, "InterestVisibility::Always"),
            Self::OwnerOnly => write!(f, "InterestVisibility::OwnerOnly"),
            Self::TeamOnly(t) => write!(f, "InterestVisibility::TeamOnly({:?})", t),
            Self::Custom(_) => write!(f, "InterestVisibility::Custom(<fn>)"),
        }
    }
}
