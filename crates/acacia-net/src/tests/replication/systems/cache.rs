use super::*;

#[test]
fn replication_tick_freshness_is_wraparound_safe() {
    let before_wrap = u32::MAX - 5;

    assert!(tick_is_newer(1, before_wrap));
    assert!(!tick_is_newer(before_wrap, 1));
    assert!(!tick_is_newer(0, before_wrap));
    assert!(tick_is_newer(before_wrap, 0));
}

#[test]
fn newest_tick_selection_crosses_wraparound() {
    let before_wrap = u32::MAX - 2;
    let mut newest = None;
    for candidate in [before_wrap, u32::MAX, 1] {
        if tick_is_newest(candidate, newest) {
            newest = Some(candidate);
        }
    }

    assert_eq!(newest, Some(1));
}

#[test]
fn persistent_snapshot_replaces_changed_value() {
    let entity = Entity::new(1, 1);
    let component = ComponentTypeId::from_raw_unchecked(7);
    let key = (entity, component);
    let mut cache = ReplicationState::new();
    cache.insert(
        key,
        CacheEntry {
            bytes: vec![0xaa].into(),
            wire_id: ReplicatedTypeId(9),
        },
    );
    cache.insert(
        key,
        CacheEntry {
            bytes: vec![0xbb].into(),
            wire_id: ReplicatedTypeId(9),
        },
    );

    assert_eq!(cache.len(), 1);
    assert_eq!(cache.by_key.get(&key).unwrap().bytes.as_ref(), [0xbb]);
    assert_eq!(cache.miss_count(), 2);
}

#[test]
fn cache_retains_only_current_component_membership() {
    let retained = (Entity::new(1, 1), ComponentTypeId::from_raw_unchecked(7));
    let removed = (Entity::new(2, 1), ComponentTypeId::from_raw_unchecked(7));
    let mut cache = ReplicationState::new();
    for key in [retained, removed] {
        cache.insert(
            key,
            CacheEntry {
                bytes: vec![0xaa].into(),
                wire_id: ReplicatedTypeId(9),
            },
        );
    }

    let evicted = cache.retain_membership(&HashSet::from([retained]));

    assert_eq!(evicted, 1);
    assert!(cache.by_key.contains_key(&retained));
    assert!(!cache.by_key.contains_key(&removed));
}
