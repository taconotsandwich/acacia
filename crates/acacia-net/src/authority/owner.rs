//! Ownership and authority-scope components.
//!
//! `NetworkOwner` marks an entity as owned (predicted) by a specific
//! connection. **Multiple entities may share a `NetworkOwner`** -- a
//! player, their vehicle, and their pet can all be owned by the same
//! connection simultaneously.
//!
//! `NetworkAuthorityScope` resolves coupled-authority cases when more than
//! one entity shares prediction authority: which one owns the transform vs.
//! which one merely inherits it through the hierarchy.

use acacia_ecs::{Component, ComponentClone};

use crate::core::net::ConnectionId;

/// Marker component declaring that `ConnectionId` owns this entity for
/// purposes of prediction authority and input acceptance.
///
/// The engine does **not** enforce one-owned-entity-per-connection: spawn
/// as many `NetworkOwner(same_id)` components as the game wants
/// (player + vehicle + pet is the canonical motivating case).
///
/// A clone leaves it off: a copy is unowned until the game gives it an
/// owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NetworkOwner(pub ConnectionId);

impl Component for NetworkOwner {
    const CLONE: ComponentClone<Self> = ComponentClone::skip();

    fn name() -> &'static str {
        "NetworkOwner"
    }
}

/// Player-drives-vehicle and similar coupled-authority cases. Annotated on
/// an entity to disambiguate which of several co-owned entities drives the
/// hierarchy transform vs. inherits it.
///
/// - [`Parent`](Self::Parent): this entity's transform drives the
///   hierarchy. Prediction runs against the transform here.
/// - [`Child`](Self::Child): transform is inherited from the parent in the
///   hierarchy; do not predict the transform locally.
/// - [`Independent`](Self::Independent): transform is predicted
///   independently of any parent (e.g. the player's input frame). This is
///   the default when no parent-driven hierarchy applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NetworkAuthorityScope {
    /// This entity's transform drives the hierarchy.
    Parent,
    /// Transform is inherited from parent; do not predict locally.
    Child,
    /// Transform is predicted independently (e.g. player input frame).
    #[default]
    Independent,
}

impl NetworkAuthorityScope {
    /// True when this scope means "do not predict the transform locally".
    /// Used by prediction/replication systems to skip transform writes.
    pub fn skip_transform_prediction(self) -> bool {
        matches!(self, NetworkAuthorityScope::Child)
    }
}

impl Component for NetworkAuthorityScope {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "NetworkAuthorityScope"
    }
}

#[cfg(test)]
#[path = "../tests/authority/owner/mod.rs"]
mod tests;
