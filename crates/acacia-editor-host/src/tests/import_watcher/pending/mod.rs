use super::*;

#[test]
fn removal_forgets_only_the_named_subtree_and_package_pruning_keeps_valid_sources() {
    let mut pending = PendingImports::default();
    for path in [
        "assets/group/a.gltf",
        "assets/group",
        "assets/group-sibling.gltf",
        "assets/disabled.psd",
    ] {
        pending.note(path.to_string());
    }
    pending.forget("assets/group");
    pending.retain(|path| path.ends_with(".gltf"));
    assert!(pending.has_pending());
    let now = Instant::now();
    assert_eq!(pending.next_batch(false, now), None);
    assert_eq!(
        pending.next_batch(false, now + BATCH_QUIET),
        Some(vec!["assets/group-sibling.gltf".to_string()])
    );
    assert!(!pending.has_pending());
}

#[test]
fn root_removal_withholds_held_groups_until_their_sources_return() {
    let mut pending = PendingImports::default();
    pending.note("assets/a.gltf".to_string());
    pending.forget("assets");
    let now = Instant::now();
    assert_eq!(pending.next_batch(false, now), None);
    assert_eq!(pending.next_batch(false, now + BATCH_QUIET), None);
    let mut held = HeldImportRetries::default();
    held.hold(["assets/a.gltf".to_string(), "assets/b.gltf".to_string()]);
    held.mark_unavailable("assets");
    assert_eq!(held.paths().count(), 2);
    held.mark_available("assets/a.gltf");
    assert_eq!(
        held.merge_if_intersects(vec!["assets/a.gltf".to_string()]),
        vec!["assets/a.gltf"]
    );
    held.mark_available("assets/b.gltf");
    assert_eq!(
        held.merge_if_intersects(vec!["assets/b.gltf".to_string()]),
        vec!["assets/a.gltf", "assets/b.gltf"]
    );
    held.hold(["assets/a.gltf".to_string(), "assets/disabled.psd".to_string()]);
    held.retain(|path| path.ends_with(".gltf"));
    assert_eq!(
        held.merge_if_intersects(vec!["assets/a.gltf".to_string()]),
        vec!["assets/a.gltf"]
    );
}

#[test]
fn directory_deletion_invalidates_prior_and_refreshed_owners_only_under_that_prefix() {
    let mut current = BTreeMap::from([
        (
            "assets/textures/removed.bin".to_string(),
            vec!["assets/old.gltf".to_string()],
        ),
        (
            "assets/textures-sibling/input.bin".to_string(),
            vec!["assets/unrelated.gltf".to_string()],
        ),
    ]);
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths(["assets/textures".to_string()], &BTreeSet::new(), &current);
    let refreshed = BTreeMap::from([(
        "assets/textures/new.bin".to_string(),
        vec!["assets/new.gltf".to_string()],
    )]);
    assert_eq!(
        apply_dependency_index_refresh(&mut current, &mut deferred, Ok(refreshed)),
        Ok(vec!["assets/new.gltf".to_string(), "assets/old.gltf".to_string()])
    );
}

#[test]
fn prior_owners_handled_by_the_next_batch_are_not_reimported_after_refresh() {
    let current = BTreeMap::from([("assets/input.bin".to_string(), vec!["assets/hero.gltf".to_string()])]);
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths(["assets/input.bin".to_string()], &BTreeSet::new(), &current);
    deferred.note_later_targets(&BTreeSet::from(["assets/hero.gltf".to_string()]));
    assert!(deferred.resolve_after_refresh(&BTreeMap::new()).is_empty());
}

#[test]
fn reconciliation_waits_for_the_existing_worker_and_remains_pending_after_repeated_failures() {
    let now = Instant::now();
    let retry = now + Duration::from_millis(400);
    let second_retry = retry + Duration::from_millis(400);
    let mut reconciliation = PendingReconciliation::default();
    assert_eq!(
        reconciliation.attempt(now, false, || panic!("no reconciliation requested")),
        Ok::<Option<()>, String>(None)
    );
    reconciliation.request();
    assert_eq!(
        reconciliation.attempt(now, true, || panic!("must not scan alongside an import")),
        Ok::<Option<()>, String>(None)
    );
    assert!(reconciliation.is_pending());
    assert_eq!(
        reconciliation.attempt(now, false, || Err::<(), _>("root missing".to_string())),
        Err("root missing".to_string())
    );
    assert_eq!(
        reconciliation.attempt(retry, false, || Err::<(), _>("root missing".to_string())),
        Ok(None)
    );
    assert!(reconciliation.is_pending());
    assert_eq!(
        reconciliation.attempt(second_retry - Duration::from_millis(1), false, || {
            panic!("a deduplicated failure must also delay the next retry")
        }),
        Ok::<Option<()>, String>(None)
    );
    assert_eq!(
        reconciliation.attempt(second_retry, false, || Ok::<_, String>("restored")),
        Ok(Some("restored"))
    );
    assert!(!reconciliation.is_pending());
    reconciliation.request();
    assert_eq!(
        reconciliation.attempt(second_retry, false, || Err::<(), _>("root missing".to_string())),
        Err("root missing".to_string())
    );
}

#[test]
fn new_requests_cannot_bypass_or_extend_a_failed_reconciliation_deadline() {
    let now = Instant::now();
    let mut reconciliation = PendingReconciliation::default();
    reconciliation.request();
    assert_eq!(
        reconciliation.attempt(now, false, || Err::<(), _>("watch unavailable".to_string())),
        Err("watch unavailable".to_string())
    );
    for elapsed in [0, 100, 399] {
        reconciliation.request();
        assert_eq!(
            reconciliation.attempt(now + Duration::from_millis(elapsed), false, || {
                panic!("a request must retain the failed retry deadline")
            }),
            Ok::<Option<()>, String>(None)
        );
        assert!(reconciliation.is_pending());
    }
    let retry = now + Duration::from_millis(400);
    assert_eq!(
        reconciliation.attempt(retry, false, || Err::<(), _>("scan failed".to_string())),
        Err("scan failed".to_string())
    );
    assert!(reconciliation.is_pending());
}

#[test]
fn a_settled_burst_leaves_as_one_sorted_batch_once_no_source_joins_for_the_window() {
    let mut pending = PendingImports::default();
    let start = Instant::now();
    let mut now = start;
    for name in ["assets/c.gltf", "assets/a.fbx", "assets/b.png", "assets/a.fbx"] {
        pending.note(name.to_string());
        assert_eq!(pending.next_batch(false, now), None);
        now += BATCH_QUIET / 2;
    }
    let last_joined = now - BATCH_QUIET / 2;
    assert!(last_joined - start >= BATCH_QUIET, "the burst outlasts one window");
    assert_eq!(
        pending.next_batch(false, last_joined + BATCH_QUIET - Duration::from_millis(1)),
        None
    );
    assert_eq!(
        pending.next_batch(false, last_joined + BATCH_QUIET),
        Some(vec![
            "assets/a.fbx".to_string(),
            "assets/b.png".to_string(),
            "assets/c.gltf".to_string(),
        ])
    );
    assert_eq!(pending.next_batch(false, last_joined + BATCH_QUIET * 4), None);
}

#[test]
fn later_settled_event_can_queue_the_same_source_again() {
    let mut pending = PendingImports::default();
    let now = Instant::now();
    pending.note("assets/a.fbx".to_string());
    assert_eq!(pending.next_batch(false, now), None);
    assert_eq!(
        pending.next_batch(false, now + BATCH_QUIET),
        Some(vec!["assets/a.fbx".to_string()])
    );
    let later = now + BATCH_QUIET * 2;
    pending.note("assets/a.fbx".to_string());
    assert_eq!(pending.next_batch(false, later), None);
    assert_eq!(
        pending.next_batch(false, later + BATCH_QUIET),
        Some(vec!["assets/a.fbx".to_string()])
    );
}

#[test]
fn in_flight_worker_retains_and_merges_later_settled_batches() {
    let mut pending = PendingImports::default();
    let now = Instant::now();
    pending.note("assets/a.fbx".to_string());
    assert_eq!(pending.next_batch(true, now), None);
    pending.note("assets/a.fbx".to_string());
    pending.note("assets/b.png".to_string());
    let joined = now + BATCH_QUIET * 2;
    assert_eq!(pending.next_batch(true, joined), None);
    assert_eq!(
        pending.pending_paths(),
        BTreeSet::from(["assets/a.fbx".to_string(), "assets/b.png".to_string(),])
    );
    // The worker frees up within the window of the last source to join; the
    // batch waits the window out, then leaves whole.
    assert_eq!(pending.next_batch(false, joined + BATCH_QUIET / 2), None);
    assert_eq!(
        pending.next_batch(false, joined + BATCH_QUIET),
        Some(vec!["assets/a.fbx".to_string(), "assets/b.png".to_string(),])
    );
}

#[test]
fn deferred_dependency_events_replay_only_unhandled_owners() {
    let path = "assets/models/shared.bin".to_string();
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths(
        [path.clone()],
        &BTreeSet::from(["assets/a.gltf".to_string()]),
        &BTreeMap::new(),
    );
    let refreshed = BTreeMap::from([(path, vec!["assets/a.gltf".to_string(), "assets/b.gltf".to_string()])]);

    assert_eq!(
        deferred.resolve_after_refresh(&refreshed),
        vec!["assets/b.gltf".to_string()]
    );
    assert!(deferred.resolve_after_refresh(&refreshed).is_empty());
}

#[test]
fn later_direct_import_covers_an_earlier_deferred_event() {
    let path = "assets/models/shared.bin".to_string();
    let owner = "assets/model.gltf".to_string();
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths([path.clone()], &BTreeSet::new(), &BTreeMap::new());
    deferred.note_later_targets(&BTreeSet::from([owner.clone()]));
    let refreshed = BTreeMap::from([(path, vec![owner])]);

    assert!(deferred.resolve_after_refresh(&refreshed).is_empty());
}

#[test]
fn deferred_dependency_events_remain_until_a_successful_refresh() {
    let path = "assets/models/missing.bin".to_string();
    let owner = "assets/model.gltf".to_string();
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths([path.clone()], &BTreeSet::new(), &BTreeMap::new());
    let mut current = BTreeMap::new();

    assert_eq!(
        apply_dependency_index_refresh(
            &mut current,
            &mut deferred,
            Err("temporary refresh failure".to_string()),
        ),
        Err("temporary refresh failure".to_string())
    );

    let refreshed = BTreeMap::from([(path, vec![owner.clone()])]);
    assert_eq!(
        apply_dependency_index_refresh(&mut current, &mut deferred, Ok(refreshed)),
        Ok(vec![owner])
    );
}

#[test]
fn held_retry_batch_merges_when_a_future_event_intersects() {
    let mut retries = HeldImportRetries::default();
    retries.hold(["assets/a.gltf".to_string(), "assets/b.gltf".to_string()]);

    assert_eq!(
        retries.merge_if_intersects(vec!["assets/b.gltf".to_string(), "assets/c.gltf".to_string(),]),
        vec![
            "assets/a.gltf".to_string(),
            "assets/b.gltf".to_string(),
            "assets/c.gltf".to_string(),
        ]
    );
    assert_eq!(
        retries.merge_if_intersects(vec!["assets/a.gltf".to_string()]),
        vec!["assets/a.gltf".to_string()]
    );
}

#[test]
fn aborted_batch_stays_held_while_unrelated_events_import_independently() {
    let mut retries = HeldImportRetries::default();
    retries.hold(["assets/a.gltf".to_string(), "assets/b.gltf".to_string()]);

    assert_eq!(
        retries.merge_if_intersects(vec!["assets/unrelated.png".to_string()]),
        vec!["assets/unrelated.png".to_string()]
    );
    assert_eq!(
        retries.merge_if_intersects(vec!["assets/b.gltf".to_string()]),
        vec!["assets/a.gltf".to_string(), "assets/b.gltf".to_string()]
    );
}

#[test]
fn intersecting_event_releases_only_matching_held_batches() {
    let mut retries = HeldImportRetries::default();
    retries.hold(["assets/a.gltf".to_string(), "assets/b.gltf".to_string()]);
    retries.hold(["assets/c.gltf".to_string(), "assets/d.gltf".to_string()]);

    assert_eq!(
        retries.merge_if_intersects(vec!["assets/b.gltf".to_string()]),
        vec!["assets/a.gltf".to_string(), "assets/b.gltf".to_string()]
    );
    assert_eq!(
        retries.merge_if_intersects(vec!["assets/d.gltf".to_string()]),
        vec!["assets/c.gltf".to_string(), "assets/d.gltf".to_string()]
    );
}
