use super::*;

#[test]
fn outbound_backpressure_does_not_create_pending_state() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(7);
    let entity = Entity::new(1, 1);
    let component = ComponentTypeId(9);
    let key = (entity, component);
    let mut state = ConnectionAckState::new();
    state.initialize_membership([key]);
    state.baselines.insert(key, vec![1].into());
    let message = ReplicationMessage {
        tick: 11,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: network_id(1),
            type_id: 3,
            full: false,
            payload: vec![1],
        }],
    };

    let failed = send_outbound_with(
        &mut state,
        conn,
        message.clone(),
        vec![PendingUpdate {
            entity,
            component,
            bytes: vec![2].into(),
            replace_existing: false,
            schedule_heartbeat: false,
        }],
        |_conn, _message| Err(NetError::Backpressure),
    );

    assert!(matches!(failed, Err(NetError::Backpressure)));
    assert!(state.pending_records().is_empty());
    assert_eq!(state.dirty_keys().collect::<Vec<_>>(), vec![key]);

    let retried = send_outbound_with(
        &mut state,
        conn,
        message,
        vec![PendingUpdate {
            entity,
            component,
            bytes: vec![2].into(),
            replace_existing: false,
            schedule_heartbeat: false,
        }],
        |sent_to, sent| {
            assert_eq!(sent_to, conn);
            assert_eq!(sent.tick, 11);
            Ok::<(), NetError>(())
        },
    );

    assert!(retried.is_ok());
    assert!(!state.heartbeat_due());
    let pending = &state.pending_records()[&(entity, component)];
    assert_eq!(pending.tick, 11);
    assert_eq!(pending.snapshot.as_ref(), [2]);
}

#[test]
fn oversized_batch_splits_once_and_requeues_the_tail() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(7);
    let component = ComponentTypeId(9);
    let keys: Vec<_> = (0..4)
        .map(|index| (Entity::new(index, 1), component))
        .collect();
    let mut state = ConnectionAckState::new();
    state.initialize_membership(keys.iter().copied());
    assert_eq!(state.take_dirty_keys(4), keys);
    let message = ReplicationMessage {
        tick: 11,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: keys
            .iter()
            .enumerate()
            .map(|(index, (_entity, _component))| DeltaEntry {
                entity: network_id(index as u64 + 1),
                type_id: 3,
                full: true,
                payload: vec![1],
            })
            .collect(),
    };
    let pending = keys
        .iter()
        .map(|(entity, component)| PendingUpdate {
            entity: *entity,
            component: *component,
            bytes: vec![2].into(),
            replace_existing: false,
            schedule_heartbeat: true,
        })
        .collect();
    let mut attempts = Vec::new();

    send_outbound_with(&mut state, conn, message, pending, |_conn, message| {
        attempts.push(message.entries.len());
        if message.entries.len() > 2 {
            Err(NetError::FrameTooLarge(message.encoded_frame_len()))
        } else {
            Ok(())
        }
    })
    .unwrap();

    assert_eq!(attempts, vec![4, 2]);
    assert_eq!(state.pending_records().len(), 2);
    assert!(state.pending_records().contains_key(&keys[0]));
    assert!(state.pending_records().contains_key(&keys[1]));
    assert_eq!(state.take_dirty_keys(4), keys[2..]);
    state.advance_ack(11);
    assert_eq!(state.baselines.len(), 2);
    assert!(!state.baselines.contains_key(&keys[2]));
}

#[test]
fn backpressure_after_split_requeues_the_whole_batch_in_order() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(7);
    let component = ComponentTypeId(9);
    let keys: Vec<_> = (0..4)
        .map(|index| (Entity::new(index, 1), component))
        .collect();
    let mut state = ConnectionAckState::new();
    state.initialize_membership(keys.iter().copied());
    state.take_dirty_keys(4);
    let message = ReplicationMessage {
        tick: 11,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: keys
            .iter()
            .enumerate()
            .map(|(index, (_entity, _component))| DeltaEntry {
                entity: network_id(index as u64 + 1),
                type_id: 3,
                full: true,
                payload: vec![1],
            })
            .collect(),
    };
    let pending = keys
        .iter()
        .map(|(entity, component)| PendingUpdate {
            entity: *entity,
            component: *component,
            bytes: vec![2].into(),
            replace_existing: false,
            schedule_heartbeat: true,
        })
        .collect();

    let result = send_outbound_with(&mut state, conn, message, pending, |_conn, message| {
        if message.entries.len() > 2 {
            Err(NetError::FrameTooLarge(message.encoded_frame_len()))
        } else {
            Err(NetError::Backpressure)
        }
    });

    assert!(matches!(result, Err(NetError::Backpressure)));
    assert!(state.pending_records().is_empty());
    assert_eq!(state.take_dirty_keys(4), keys);
}

#[test]
fn singleton_oversize_is_quarantined_until_the_value_changes() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(7);
    let key = (Entity::new(1, 1), ComponentTypeId(9));
    let mut state = ConnectionAckState::new();
    state.initialize_membership([key]);
    state.take_dirty_keys(1);
    let message = ReplicationMessage {
        tick: 11,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: network_id(1),
            type_id: 3,
            full: true,
            payload: vec![1],
        }],
    };
    let pending = vec![PendingUpdate {
        entity: key.0,
        component: key.1,
        bytes: vec![2].into(),
        replace_existing: false,
        schedule_heartbeat: true,
    }];

    send_outbound_with(&mut state, conn, message, pending, |_conn, message| {
        Err(NetError::FrameTooLarge(message.encoded_frame_len()))
    })
    .unwrap();

    assert!(state.is_oversized(key));
    assert!(state.pending_records().is_empty());
    assert!(state.take_dirty_keys(1).is_empty());

    state.mark_dirty(key);
    assert!(!state.is_oversized(key));
    assert_eq!(state.take_dirty_keys(1), vec![key]);
    state.mark_oversized(key);
    state.remove_membership(key);
    assert_eq!(state.oversized_len(), 0);
}

#[test]
fn removal_backpressure_and_readd_keep_state_transactional() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(8);
    let key = (Entity::new(1, 1), ComponentTypeId(9));
    let mut state = ConnectionAckState::new();
    state.mark_sent(key);
    state.queue_component_removal(key);
    let message = ReplicationMessage {
        tick: 12,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: vec![ComponentRemoval {
            entity: network_id(1),
            type_id: 3,
        }],
        entries: Vec::new(),
    };

    let failed = send_outbound_with(
        &mut state,
        conn,
        message.clone(),
        Vec::new(),
        |_conn, _message| Err(NetError::Backpressure),
    );
    assert!(matches!(failed, Err(NetError::Backpressure)));
    assert_eq!(
        state.component_removal_keys().collect::<Vec<_>>(),
        vec![key]
    );

    state.cancel_component_removal(key);
    assert!(state.component_removal_keys().next().is_none());
    state.queue_component_removal(key);
    assert_eq!(
        state.component_removal_keys().collect::<Vec<_>>(),
        vec![key]
    );

    send_outbound_with(&mut state, conn, message, Vec::new(), |_conn, _message| {
        Ok::<(), NetError>(())
    })
    .unwrap();
    state.commit_component_removals([key]);
    assert!(state.component_removal_keys().next().is_none());
}

#[test]
fn ack_backpressure_keeps_the_ack_retryable() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(9);
    let mut state = ClientAckCursor {
        last_received_tick: 17,
        last_acked_tick: 12,
        pending_ack_to: Some(conn),
    };

    let failed = send_pending_ack_with(&mut state, |_conn, _ack| Err(NetError::Backpressure));

    assert!(matches!(failed, Err(NetError::Backpressure)));
    assert_eq!(state.last_acked_tick, 12);

    let retried = send_pending_ack_with(&mut state, |sent_to, ack| {
        assert_eq!(sent_to, conn);
        assert_eq!(ack.tick, 17);
        Ok::<(), NetError>(())
    });

    assert!(matches!(retried, Ok(true)));
    assert_eq!(state.last_acked_tick, 17);
}

#[test]
fn heartbeat_backpressure_keeps_the_heartbeat_retryable() {
    use crate::core::net::ConnectionId;

    let conn = ConnectionId(9);
    let mut state = ConnectionAckState::new();
    state.record_sent_message(Some(17));
    let heartbeat = ReplicationMessage {
        tick: 18,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: Vec::new(),
    };

    let failed = send_outbound_with(
        &mut state,
        conn,
        heartbeat.clone(),
        Vec::new(),
        |_conn, _message| Err(NetError::Backpressure),
    );
    assert!(matches!(failed, Err(NetError::Backpressure)));
    assert!(state.heartbeat_due());

    send_outbound_with(
        &mut state,
        conn,
        heartbeat,
        Vec::new(),
        |_conn, _message| Ok::<(), NetError>(()),
    )
    .unwrap();
    assert!(!state.heartbeat_due());
}
