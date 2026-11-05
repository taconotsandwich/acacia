use super::*;

#[test]
fn advance_ack_promotes_pending_to_baselines() {
    let mut state = ConnectionAckState::new();
    let e = Entity::new(0, 1);
    let later = Entity::new(1, 1);
    let cid = ComponentTypeId(42);
    state.insert_pending(e, cid, 2, vec![4, 5, 6]);
    state.insert_pending(later, cid, 3, vec![7, 8, 9]);

    let result = state.advance_ack(2);
    assert_eq!(result, 2);
    assert_eq!(state.baselines[&(e, cid)].as_ref(), [4, 5, 6]);
    // Tick 3 still pending.
    assert_eq!(state.pending[&(later, cid)].tick, 3);
    assert!(!state.pending.contains_key(&(e, cid)));
}

#[cfg(feature = "interest")]
#[test]
fn connection_relevancy_prunes_only_the_tracked_connection() {
    let tracked = ConnectionId(1);
    let untracked = ConnectionId(2);
    let relevant = Entity::new(1, 1);
    let absent = Entity::new(2, 1);
    let component = ComponentTypeId(42);
    let mut acks = ReplicationAcks::new();

    for conn in [tracked, untracked] {
        let state = acks.ensure(conn);
        state
            .baselines
            .insert((relevant, component), vec![1].into());
        state.baselines.insert((absent, component), vec![2].into());
        state.insert_pending(relevant, component, 3, vec![3]);
        state.insert_pending(absent, component, 4, vec![4]);
        state.mark_oversized((absent, component));
    }

    acks.retain_connection_relevancy(tracked, &HashSet::from([relevant]));

    let tracked_state = acks.get(tracked).unwrap();
    assert!(tracked_state.baselines.contains_key(&(relevant, component)));
    assert!(!tracked_state.baselines.contains_key(&(absent, component)));
    assert!(tracked_state.pending.contains_key(&(relevant, component)));
    assert!(!tracked_state.pending.contains_key(&(absent, component)));
    assert!(!tracked_state.is_oversized((absent, component)));

    let untracked_state = acks.get(untracked).unwrap();
    assert!(untracked_state.baselines.contains_key(&(absent, component)));
    assert!(untracked_state.pending.contains_key(&(absent, component)));
    assert!(untracked_state.is_oversized((absent, component)));
}

#[test]
fn advance_ack_ignores_older_acks() {
    let mut state = ConnectionAckState::new();
    state.last_acked_tick = 5;
    let new_tick = state.advance_ack(3);
    assert_eq!(new_tick, 5);
}

#[test]
fn advance_ack_accepts_wraparound_ack() {
    // Mirrors prediction/seq.rs wraparound semantics: a post-wrap ack of
    // `1` against a `last_acked_tick` near `u32::MAX` must be accepted,
    // not discarded.
    let mut state = ConnectionAckState::new();
    state.last_acked_tick = u32::MAX - 5;

    let e = Entity::new(1, 1);
    let cid = ComponentTypeId(7);
    state.insert_pending(e, cid, u32::MAX - 4, vec![0xaa; 4]);
    state.insert_pending(e, cid, 1, vec![0xbb; 4]);

    // Ack tick 1 is "after" u32::MAX - 5 under wraparound semantics.
    let new_tick = state.advance_ack(1);
    assert_eq!(new_tick, 1);
    // Latest wins as baseline. With wraparound-safe ordering, u32::MAX-4
    // is before 1, so 1's bytes are the baseline.
    assert_eq!(state.baselines[&(e, cid)].as_ref(), [0xbb; 4]);
    assert!(state.pending.is_empty());
}

#[test]
fn first_nonzero_ack_near_max_is_accepted() {
    let mut state = ConnectionAckState::new();
    let entity = Entity::new(1, 1);
    let component = ComponentTypeId(7);
    state.insert_pending(entity, component, u32::MAX - 2, vec![0xaa]);

    assert_eq!(state.advance_ack(u32::MAX - 1), u32::MAX - 1);
    assert_eq!(state.baselines[&(entity, component)].as_ref(), [0xaa]);
}

#[test]
fn zero_ack_keeps_the_uninitialized_sentinel() {
    let mut state = ConnectionAckState::new();
    assert_eq!(state.advance_ack(0), 0);
    assert_eq!(state.last_acked_tick, 0);
}

#[test]
fn membership_prunes_baselines_and_pending_together() {
    let mut state = ConnectionAckState::new();
    let retained = (Entity::new(1, 1), ComponentTypeId(7));
    let removed = (Entity::new(2, 1), ComponentTypeId(7));
    state.initialize_membership([retained, removed]);
    state.baselines.insert(retained, vec![1].into());
    state.baselines.insert(removed, vec![2].into());
    state.insert_pending(retained.0, retained.1, 3, vec![3]);
    state.insert_pending(removed.0, removed.1, 4, vec![4]);

    state.retain_membership(&HashSet::from([retained]));

    assert_eq!(state.baselines.len(), 1);
    assert!(state.baselines.contains_key(&retained));
    assert_eq!(state.pending.len(), 1);
    assert!(state.pending.contains_key(&retained));
    assert_eq!(state.pending_snapshot_bytes(), 1);
    assert!(state.dirty_keys().next().is_none());
}

#[test]
fn dirty_admission_is_ordered_and_deduplicated() {
    let component = ComponentTypeId(7);
    let first = (Entity::new(1, 1), component);
    let second = (Entity::new(2, 1), component);
    let third = (Entity::new(3, 1), component);
    let mut state = ConnectionAckState::new();

    state.initialize_membership([first, second, first, third]);
    assert_eq!(
        state.dirty_keys().collect::<Vec<_>>(),
        vec![first, second, third]
    );

    assert_eq!(
        state.take_dirty_keys(usize::MAX),
        vec![first, second, third]
    );
    assert!(state.dirty_keys().next().is_none());

    state.requeue_dirty([second, first, second, third]);
    assert_eq!(
        state.dirty_keys().collect::<Vec<_>>(),
        vec![second, first, third]
    );
}

#[test]
fn available_pending_slots_tracks_the_admission_boundary() {
    let mut state = ConnectionAckState::new();
    let component = ComponentTypeId(7);
    assert_eq!(state.available_pending_slots(), MAX_PENDING_PER_CONN);

    for index in 0..MAX_PENDING_PER_CONN - 1 {
        state.insert_pending(
            Entity::new(index as u32, 1),
            component,
            1,
            vec![index as u8],
        );
    }
    assert_eq!(state.available_pending_slots(), 1);

    state.insert_pending(
        Entity::new(MAX_PENDING_PER_CONN as u32, 1),
        component,
        1,
        vec![0xff],
    );
    assert_eq!(state.available_pending_slots(), 0);
}

#[test]
fn replacing_pending_history_preserves_other_keys_and_capacity() {
    let component = ComponentTypeId(7);
    let replaced = Entity::new(1, 1);
    let retained = Entity::new(2, 1);
    let mut state = ConnectionAckState::new();
    state.insert_pending(replaced, component, 1, vec![1]);
    state.insert_pending(replaced, component, 2, vec![2]);
    state.insert_pending(retained, component, 2, vec![20]);

    assert!(state.replace_pending(replaced, component, 3, vec![3]));

    assert_eq!(state.pending.len(), 2);
    assert_eq!(state.pending[&(replaced, component)].tick, 3);
    assert_eq!(state.pending[&(replaced, component)].snapshot.as_ref(), [3]);
    assert_eq!(
        state.pending[&(retained, component)].snapshot.as_ref(),
        [20]
    );
    assert_eq!(
        state
            .latest_pending_bytes((replaced, component))
            .unwrap()
            .as_ref(),
        [3]
    );
    assert_eq!(state.pending_snapshot_bytes(), 2);
}

#[test]
fn acknowledged_snapshot_stays_dirty_until_current_value_is_compared() {
    let acknowledged = (Entity::new(1, 1), ComponentTypeId(7));
    let unsent = (Entity::new(2, 1), ComponentTypeId(7));
    let mut state = ConnectionAckState::new();
    state.initialize_membership([acknowledged, unsent]);
    state.insert_pending(acknowledged.0, acknowledged.1, 4, vec![4]);

    state.advance_ack(4);

    assert_eq!(state.baselines[&acknowledged].as_ref(), [4]);
    assert_eq!(
        state.dirty_keys().collect::<HashSet<_>>(),
        HashSet::from([unsent])
    );
    state.clear_dirty(acknowledged);
    assert_eq!(
        state.dirty_keys().collect::<HashSet<_>>(),
        HashSet::from([unsent])
    );
}

#[test]
fn newer_unacknowledged_full_replaces_older_pending_snapshot() {
    let key = (Entity::new(1, 1), ComponentTypeId(7));
    let mut state = ConnectionAckState::new();
    state.initialize_membership([key]);
    state.insert_pending(key.0, key.1, 4, vec![4]);
    state.mark_dirty(key);
    assert_eq!(state.take_dirty_keys(1), vec![key]);
    state.replace_pending(key.0, key.1, 5, vec![5]);

    state.advance_ack(4);

    assert!(!state.baselines.contains_key(&key));
    assert_eq!(state.pending[&key].tick, 5);
    assert!(state.dirty_keys().next().is_none());
    state.advance_ack(5);
    assert!(state.take_dirty_keys(1).is_empty());
    assert_eq!(state.baselines[&key].as_ref(), [5]);
}

#[test]
fn insert_pending_caps_at_max_per_conn() {
    let mut state = ConnectionAckState::new();
    let cid = ComponentTypeId(42);
    // Fill the cap.
    for t in 1..=MAX_PENDING_PER_CONN as u32 {
        let inserted = state.insert_pending(Entity::new(t, 1), cid, t, vec![t as u8]);
        assert!(inserted, "tick={t} should have been inserted");
    }
    assert_eq!(state.pending.len(), MAX_PENDING_PER_CONN);
    // One more push is deferred without damaging acknowledged history.
    let newest = Entity::new(MAX_PENDING_PER_CONN as u32 + 1, 1);
    let inserted = state.insert_pending(newest, cid, MAX_PENDING_PER_CONN as u32 + 1, vec![0xff]);
    assert!(!inserted);
    assert_eq!(state.pending.len(), MAX_PENDING_PER_CONN);
    assert!(state.pending.contains_key(&(Entity::new(1, 1), cid)));
    assert!(!state.pending.contains_key(&(newest, cid)));
}

#[test]
fn unacknowledged_full_history_stays_sendable_past_pending_cap() {
    let mut state = ConnectionAckState::new();
    let entity = Entity::new(0, 1);
    let component = ComponentTypeId(42);
    let key = (entity, component);
    state.initialize_membership([key]);

    for tick in 1..=(MAX_PENDING_PER_CONN as u32 + 64) {
        assert!(state.insert_pending(entity, component, tick, vec![tick as u8]));
    }

    assert_eq!(state.pending.len(), 1);
    assert_eq!(state.pending[&key].tick, MAX_PENDING_PER_CONN as u32 + 64);
    assert_eq!(state.pending_snapshot_bytes(), 1);
    assert!(state.dirty_keys().next().is_none());
}

#[test]
fn pending_bytes_bound_257_large_snapshots_without_eviction() {
    let mut state = ConnectionAckState::new();
    let component = ComponentTypeId(42);
    let snapshot: Arc<[u8]> = vec![0x5a; 70 * 1024].into();
    state.configure_pending_limits(512, MAX_PENDING_BYTES_PER_CONN);

    let accepted = (0..257u32)
        .filter(|index| {
            state.insert_pending(
                Entity::new(*index, 1),
                component,
                index + 1,
                snapshot.clone(),
            )
        })
        .count();
    let expected = MAX_PENDING_BYTES_PER_CONN / snapshot.len();

    assert_eq!(accepted, expected);
    assert_eq!(state.pending.len(), expected);
    assert_eq!(state.pending_snapshot_bytes(), expected * snapshot.len());
    assert!(state.pending.contains_key(&(Entity::new(0, 1), component)));
    assert!(
        !state
            .pending
            .contains_key(&(Entity::new(expected as u32, 1), component))
    );
}

#[test]
fn fair_dirty_admission_alternates_hot_and_cold_keys() {
    let component = ComponentTypeId(42);
    let cold_a = (Entity::new(1, 1), component);
    let cold_b = (Entity::new(2, 1), component);
    let hot_a = (Entity::new(3, 1), component);
    let hot_b = (Entity::new(4, 1), component);
    let mut state = ConnectionAckState::new();
    state.initialize_membership([cold_a, cold_b]);
    state.requeue_dirty([hot_a, hot_b]);

    assert_eq!(state.take_dirty_keys(4), vec![hot_a, cold_a, hot_b, cold_b]);
}

#[test]
fn cold_start_16384_keys_is_bounded_and_lossless() {
    const KEY_COUNT: usize = 16_384;
    const BATCH: usize = 256;
    let component = ComponentTypeId(42);
    let mut state = ConnectionAckState::new();
    state.initialize_membership(
        (0..KEY_COUNT).map(|index| (Entity::new(index as u32, 1), component)),
    );

    let mut seen = HashSet::with_capacity(KEY_COUNT);
    let mut batches = 0;
    loop {
        let admitted = state.take_dirty_keys(BATCH);
        if admitted.is_empty() {
            break;
        }
        assert!(admitted.len() <= BATCH);
        seen.extend(admitted);
        batches += 1;
    }

    assert_eq!(batches, KEY_COUNT / BATCH);
    assert_eq!(seen.len(), KEY_COUNT);
    assert!(state.dirty_keys().next().is_none());
}

#[test]
fn dirty_during_flight_survives_until_ack_comparison() {
    let key = (Entity::new(1, 1), ComponentTypeId(42));
    let mut state = ConnectionAckState::new();
    state.initialize_membership([key]);
    state.take_dirty_keys(1);
    state.baselines.insert(key, vec![0].into());
    assert!(state.insert_pending(key.0, key.1, 7, vec![1]));

    state.mark_dirty(key);
    assert!(state.take_dirty_keys(1).is_empty());
    state.advance_ack(7);

    assert_eq!(state.take_dirty_keys(1), vec![key]);
    assert_eq!(state.baselines[&key].as_ref(), [1]);
}

#[test]
fn changed_unacknowledged_full_snapshot_is_immediately_retryable() {
    let key = (Entity::new(1, 1), ComponentTypeId(42));
    let mut state = ConnectionAckState::new();
    state.initialize_membership([key]);
    state.take_dirty_keys(1);
    assert!(state.insert_pending(key.0, key.1, 7, vec![1]));

    state.mark_dirty(key);

    assert_eq!(state.take_dirty_keys(1), vec![key]);
    assert!(state.dirty_during_flight.is_empty());
}

#[test]
fn acknowledgement_clears_only_the_heartbeat_it_covers() {
    let key = (Entity::new(1, 1), ComponentTypeId(42));
    let mut state = ConnectionAckState::new();
    state.insert_pending(key.0, key.1, 2, vec![2]);
    state.record_sent_message(Some(2));

    state.advance_ack(1);
    assert!(state.heartbeat_due());

    state.advance_ack(2);
    assert!(!state.heartbeat_due());
}

#[test]
fn cmp_tick_handles_wraparound() {
    assert_eq!(cmp_tick(0, u32::MAX), Ordering::Greater);
    assert_eq!(cmp_tick(u32::MAX, 0), Ordering::Less);
    assert_eq!(cmp_tick(5, 5), Ordering::Equal);
    assert_eq!(cmp_tick(1, u32::MAX - 1), Ordering::Greater);
    assert_eq!(cmp_tick(u32::MAX - 1, 1), Ordering::Less);
}

#[test]
fn forget_entity_prunes_every_entity_scoped_state() {
    let target = Entity::new(1, 1);
    let retained = Entity::new(2, 1);
    let baseline_component = ComponentTypeId(1);
    let pending_component = ComponentTypeId(2);
    let cold_component = ComponentTypeId(3);
    let hot_component = ComponentTypeId(4);
    let in_flight_component = ComponentTypeId(5);
    let oversized_component = ComponentTypeId(6);

    let target_baseline = (target, baseline_component);
    let retained_baseline = (retained, baseline_component);
    let target_pending = (target, pending_component);
    let retained_pending = (retained, pending_component);
    let target_cold = (target, cold_component);
    let retained_cold = (retained, cold_component);
    let target_hot = (target, hot_component);
    let retained_hot = (retained, hot_component);
    let target_in_flight = (target, in_flight_component);
    let retained_in_flight = (retained, in_flight_component);
    let target_oversized = (target, oversized_component);
    let retained_oversized = (retained, oversized_component);

    let mut state = ConnectionAckState::new();
    state.baselines.insert(target_baseline, vec![1, 2].into());
    state.baselines.insert(retained_baseline, vec![3, 4].into());
    state.baselines.insert(target_in_flight, vec![5].into());
    state.baselines.insert(retained_in_flight, vec![6].into());

    assert!(state.insert_pending(target_pending.0, target_pending.1, 10, vec![7; 3]));
    assert!(state.insert_pending(retained_pending.0, retained_pending.1, 11, vec![8; 7]));
    assert!(state.insert_pending(target_in_flight.0, target_in_flight.1, 12, vec![9; 5]));
    assert!(state.insert_pending(retained_in_flight.0, retained_in_flight.1, 13, vec![10; 11],));
    assert_eq!(state.pending_snapshot_bytes(), 26);

    state.initialize_membership([target_cold, retained_cold]);
    state.requeue_dirty([target_hot, retained_hot]);
    state.mark_dirty(target_in_flight);
    state.mark_dirty(retained_in_flight);
    state.mark_oversized(target_oversized);
    state.mark_oversized(retained_oversized);

    assert!(state.hot_dirty.contains(&target_hot));
    assert!(state.hot_dirty.contains(&retained_hot));
    assert!(state.cold_dirty.contains(&target_cold));
    assert!(state.cold_dirty.contains(&retained_cold));
    assert!(state.dirty_during_flight.contains(&target_in_flight));
    assert!(state.dirty_during_flight.contains(&retained_in_flight));
    assert!(state.is_oversized(target_oversized));
    assert!(state.is_oversized(retained_oversized));

    #[cfg(feature = "interest")]
    {
        let relevant = HashSet::from([target, retained]);
        let (entered, became_unrestricted) = state.replace_relevancy(Some(&relevant));
        assert_eq!(entered.into_iter().collect::<HashSet<_>>(), relevant);
        assert!(!became_unrestricted);
    }

    state.forget_entity(target);

    assert!(
        state
            .baselines
            .keys()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .pending
            .keys()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .hot_dirty
            .iter()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .hot_order
            .iter()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .cold_dirty
            .iter()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .cold_order
            .iter()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .dirty_during_flight
            .iter()
            .all(|(entity, _component)| *entity != target)
    );
    assert!(
        state
            .oversized
            .iter()
            .all(|(entity, _component)| *entity != target)
    );

    assert_eq!(state.baselines.len(), 2);
    assert_eq!(state.baselines[&retained_baseline].as_ref(), [3, 4]);
    assert_eq!(state.baselines[&retained_in_flight].as_ref(), [6]);
    assert_eq!(state.pending.len(), 2);
    assert_eq!(state.pending[&retained_pending].snapshot.as_ref(), [8; 7]);
    assert_eq!(
        state.pending[&retained_in_flight].snapshot.as_ref(),
        [10; 11]
    );
    assert_eq!(state.pending_snapshot_bytes(), 18);
    assert_eq!(
        state.dirty_keys().collect::<HashSet<_>>(),
        HashSet::from([retained_hot, retained_cold])
    );
    assert!(state.dirty_during_flight.contains(&retained_in_flight));
    assert_eq!(state.oversized_len(), 1);
    assert!(state.is_oversized(retained_oversized));

    #[cfg(feature = "interest")]
    assert_eq!(state.relevant_entities, Some(HashSet::from([retained])));
}
