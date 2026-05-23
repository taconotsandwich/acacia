//! Ownership and authority-scope components.
//!
//! `NetworkOwner` marks an entity as owned (predicted) by a specific
//! connection. **Multiple entities may share a `NetworkOwner`** -- a
//! player, their vehicle, and their pet can all be owned by the same
//! connection simultaneously (Con 8 mitigation, spec ~line 614).
//!
//! `NetworkAuthorityScope` resolves coupled-authority cases when more than
//! one entity shares prediction authority: which one owns the transform vs.
//! which one merely inherits it through the hierarchy.

use acacia_ecs::Component;

use crate::core::net::ConnectionId;

/// Marker component declaring that `ConnectionId` owns this entity for
/// purposes of prediction authority and input acceptance.
///
/// The engine does **not** enforce one-owned-entity-per-connection: spawn
/// as many `NetworkOwner(same_id)` components as the game wants
/// (player + vehicle + pet is the canonical motivating case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NetworkOwner(pub ConnectionId);

impl Component for NetworkOwner {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetworkAuthorityScope {
    /// This entity's transform drives the hierarchy.
    Parent,
    /// Transform is inherited from parent; do not predict locally.
    Child,
    /// Transform is predicted independently (e.g. player input frame).
    Independent,
}

impl NetworkAuthorityScope {
    /// True when this scope means "do not predict the transform locally".
    /// Used by prediction/replication systems to skip transform writes.
    pub fn skip_transform_prediction(self) -> bool {
        matches!(self, NetworkAuthorityScope::Child)
    }
}

impl Default for NetworkAuthorityScope {
    fn default() -> Self {
        Self::Independent
    }
}

impl Component for NetworkAuthorityScope {
    fn name() -> &'static str {
        "NetworkAuthorityScope"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::net::ConnectionId;

    #[test]
    fn network_owner_component_name() {
        assert_eq!(NetworkOwner::name(), "NetworkOwner");
    }

    #[test]
    fn network_authority_scope_default_is_independent() {
        assert_eq!(
            NetworkAuthorityScope::default(),
            NetworkAuthorityScope::Independent
        );
    }

    #[test]
    fn network_authority_scope_skip_transform_prediction() {
        assert!(!NetworkAuthorityScope::Parent.skip_transform_prediction());
        assert!(NetworkAuthorityScope::Child.skip_transform_prediction());
        assert!(!NetworkAuthorityScope::Independent.skip_transform_prediction());
    }

    #[test]
    fn network_owner_carries_connection_id() {
        let owner = NetworkOwner(ConnectionId(42));
        assert_eq!(owner.0, ConnectionId(42));
    }
}
