use super::*;
use crate::replication::systems::server_identity::{connection_plan_for_test, identity_for_test};

fn network_id(value: u64) -> crate::replication::entity::NetworkEntityId {
    crate::replication::entity::NetworkEntityId::new(value).unwrap()
}

#[test]
fn planning_honors_exact_frame_budget_and_defers_logical_leaving() {
    let component = ComponentTypeId(9);
    let logical_leaving = Entity::new(1, 1);
    let first = Entity::new(2, 1);
    let second = Entity::new(3, 1);
    let identities = [
        (logical_leaving, network_id(1)),
        (first, network_id(2)),
        (second, network_id(128)),
    ];
    let identity = identity_for_test(identities);
    let connection = connection_plan_for_test(identities);
    let desired = HashSet::from([first, second]);
    let candidates = [
        (logical_leaving, component),
        (second, component),
        (first, component),
    ];
    let wire_ids = HashMap::from([(component, ReplicatedTypeId(30))]);
    let first_removal = ComponentRemoval {
        entity: network_id(2),
        type_id: 30,
    };
    let second_removal = ComponentRemoval {
        entity: network_id(128),
        type_id: 30,
    };

    let none = plan(
        &identity,
        &connection,
        &desired,
        &candidates,
        &wire_ids,
        first_removal.encoded_len() - 1,
    );
    assert!(none.keys.is_empty());

    let one = plan(
        &identity,
        &connection,
        &desired,
        &candidates,
        &wire_ids,
        first_removal
            .encoded_len()
            .saturating_add(second_removal.encoded_len() - 1),
    );
    assert_eq!(one.keys, vec![(first, component)]);
    assert_eq!(one.wire.len(), 1);
    assert_eq!(one.wire[0].entity, network_id(2));
    assert_eq!(one.encoded_bytes, first_removal.encoded_len());
}
