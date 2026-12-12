use super::*;
use crate::core::net::ConnectionId;

#[test]
fn network_owner_component_name() {
    assert_eq!(NetworkOwner::name(), "NetworkOwner");
}

#[test]
fn network_authority_scope_default_is_independent() {
    assert_eq!(NetworkAuthorityScope::default(), NetworkAuthorityScope::Independent);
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

#[test]
fn a_cloned_networked_node_starts_unowned_and_keeps_its_scope() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<NetworkAuthorityScope>("NetworkAuthorityScope");
    let entity = world.spawn();
    world.add_component(entity, NetworkOwner(ConnectionId(7)));
    world.add_component(entity, NetworkAuthorityScope::Child);

    let copy = world.clone_entity_recursive(entity, None).expect("live entity clones");

    assert!(world.get_component::<NetworkOwner>(copy).is_none());
    assert_eq!(
        world.get_component::<NetworkAuthorityScope>(copy).as_deref(),
        Some(&NetworkAuthorityScope::Child)
    );
    assert_eq!(
        world.get_component::<NetworkOwner>(entity).as_deref(),
        Some(&NetworkOwner(ConnectionId(7)))
    );
}
