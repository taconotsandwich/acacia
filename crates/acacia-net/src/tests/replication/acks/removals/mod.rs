use super::*;

#[test]
fn component_removal_stays_retryable_until_send_commit() {
    let key = (Entity::new(3, 1), ComponentTypeId(9));
    let mut state = ConnectionAckState::new();

    state.queue_component_removal(key);
    assert!(state.component_removal_keys().next().is_none());

    state.mark_sent(key);
    state.baselines.insert(key, vec![1].into());
    assert!(state.insert_pending(key.0, key.1, 2, vec![2]));
    state.queue_component_removal(key);
    assert_eq!(
        state.component_removal_keys().collect::<Vec<_>>(),
        vec![key]
    );
    assert!(!state.baselines.contains_key(&key));
    assert!(state.pending.is_empty());
    assert_eq!(state.pending_snapshot_bytes(), 0);

    state.cancel_component_removal(key);
    assert!(state.component_removal_keys().next().is_none());
    assert!(state.removals.sent_membership.contains(&key));

    state.queue_component_removal(key);
    assert_eq!(
        state.component_removal_keys().collect::<Vec<_>>(),
        vec![key]
    );
    state.commit_component_removals([key]);
    assert!(state.component_removal_keys().next().is_none());
    assert!(!state.removals.sent_membership.contains(&key));
}

#[test]
fn forgetting_entity_clears_component_removal_state() {
    let entity = Entity::new(4, 1);
    let key = (entity, ComponentTypeId(9));
    let mut state = ConnectionAckState::new();
    state.mark_sent(key);
    state.queue_component_removal(key);

    state.forget_entity(entity);

    assert!(state.component_removal_keys().next().is_none());
    assert!(!state.removals.sent_membership.contains(&key));
}

#[test]
fn replication_acks_queue_and_cancel_for_every_connection() {
    let key = (Entity::new(5, 1), ComponentTypeId(11));
    let mut acks = ReplicationAcks::new();
    for connection in [crate::ConnectionId(1), crate::ConnectionId(2)] {
        acks.ensure(connection).mark_sent(key);
    }

    acks.queue_component_removal(key);
    assert!(
        acks.iter()
            .all(|(_, state)| state.component_removal_keys().eq([key]))
    );

    acks.cancel_component_removal(key);
    assert!(
        acks.iter()
            .all(|(_, state)| state.component_removal_keys().next().is_none())
    );
}
