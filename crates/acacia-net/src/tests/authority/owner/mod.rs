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
