use super::*;

#[test]
fn remove_then_recreate_restores_the_held_atomic_retry_group() {
    let mut pending_imports = PendingImports::default();
    pending_imports.note("assets/removed.gltf".to_string());
    pending_imports.note("assets/pending.gltf".to_string());
    let mut retries = HeldImportRetries::default();
    let mut flight = Some(ImportFlight::new(
        EditorJobId::from_u64(46),
        ImportBatchCancellation::new(),
        vec![
            "assets/removed.gltf".to_string(),
            "assets/retry.gltf".to_string(),
        ],
    ));
    let importable_exts = HashSet::from(["gltf".to_string()]);
    let mut direct_targets = BTreeSet::new();

    apply_direct_import_event(
        &mut pending_imports,
        &mut retries,
        &mut flight,
        &mut direct_targets,
        "assets/removed.gltf",
        EventState::Removed,
        &importable_exts,
    );
    flight
        .as_mut()
        .expect("active flight")
        .retain_expanded_sources(&[
            "assets/removed.gltf".to_string(),
            "assets/expanded.gltf".to_string(),
        ]);
    let retry = flight.expect("active flight").into_retry_batch();
    retries.hold_with_unavailable(retry.paths, retry.unavailable);

    assert_eq!(
        pending_imports.pending_paths(),
        BTreeSet::from(["assets/pending.gltf".to_string()])
    );
    assert_eq!(
        retries.merge_if_intersects(vec!["assets/retry.gltf".to_string()]),
        vec!["assets/retry.gltf".to_string()]
    );
    assert!(direct_targets.is_empty());

    apply_direct_import_event(
        &mut pending_imports,
        &mut retries,
        &mut None,
        &mut direct_targets,
        "assets/removed.gltf",
        EventState::Present,
        &importable_exts,
    );
    assert_eq!(
        retries.merge_if_intersects(direct_targets.into_iter().collect()),
        vec![
            "assets/expanded.gltf".to_string(),
            "assets/removed.gltf".to_string(),
            "assets/retry.gltf".to_string(),
        ]
    );
}

#[test]
fn directory_removal_marks_pending_held_and_active_descendants_unavailable() {
    let mut pending_imports = PendingImports::default();
    pending_imports.note("assets/group/pending.gltf".to_string());
    pending_imports.note("assets/sibling.gltf".to_string());
    let mut retries = HeldImportRetries::default();
    retries.hold([
        "assets/group/held.gltf".to_string(),
        "assets/held-sibling.gltf".to_string(),
    ]);
    let mut flight = Some(ImportFlight::new(
        EditorJobId::from_u64(47),
        ImportBatchCancellation::new(),
        vec![
            "assets/group/active.gltf".to_string(),
            "assets/active-sibling.gltf".to_string(),
        ],
    ));
    let mut direct_targets = BTreeSet::from([
        "assets/group/direct.gltf".to_string(),
        "assets/direct-sibling.gltf".to_string(),
    ]);

    apply_direct_import_event(
        &mut pending_imports,
        &mut retries,
        &mut flight,
        &mut direct_targets,
        "assets/group",
        EventState::Removed,
        &HashSet::from(["gltf".to_string()]),
    );
    apply_direct_import_event(
        &mut pending_imports,
        &mut retries,
        &mut flight,
        &mut direct_targets,
        "assets/group",
        EventState::Present,
        &HashSet::from(["gltf".to_string()]),
    );
    flight
        .as_mut()
        .expect("active flight")
        .retain_expanded_sources(&["assets/group/expanded.gltf".to_string()]);
    let retry = flight.expect("active flight").into_retry_batch();

    assert_eq!(
        pending_imports.pending_paths(),
        BTreeSet::from(["assets/sibling.gltf".to_string()])
    );
    assert_eq!(
        direct_targets,
        BTreeSet::from(["assets/direct-sibling.gltf".to_string()])
    );
    assert_eq!(
        retry.paths,
        vec![
            "assets/active-sibling.gltf".to_string(),
            "assets/group/active.gltf".to_string(),
            "assets/group/expanded.gltf".to_string(),
        ]
    );
    assert_eq!(
        retry.unavailable,
        vec![
            "assets/group/active.gltf".to_string(),
            "assets/group/expanded.gltf".to_string(),
        ]
    );
    assert!(
        retries
            .merge_if_intersects(vec!["assets/group/held.gltf".to_string()])
            .is_empty()
    );
}

#[test]
fn present_then_removed_in_one_drain_does_not_queue_the_missing_source() {
    let mut pending_imports = PendingImports::default();
    let mut retries = HeldImportRetries::default();
    let mut flight = None;
    let mut direct_targets = BTreeSet::new();
    let importable_exts = HashSet::from(["gltf".to_string()]);

    apply_direct_import_event(
        &mut pending_imports,
        &mut retries,
        &mut flight,
        &mut direct_targets,
        "assets/temporary.gltf",
        EventState::Present,
        &importable_exts,
    );
    apply_direct_import_event(
        &mut pending_imports,
        &mut retries,
        &mut flight,
        &mut direct_targets,
        "assets/temporary.gltf",
        EventState::Removed,
        &importable_exts,
    );

    assert!(direct_targets.is_empty());
    assert!(!pending_imports.has_pending());
}

#[test]
fn package_refresh_prunes_queued_paths_without_an_importer() {
    let mut pending_imports = PendingImports::default();
    pending_imports.note("assets/kept.gltf".to_string());
    pending_imports.note("assets/disabled.psd".to_string());
    let mut retries = HeldImportRetries::default();
    retries.hold([
        "assets/kept.gltf".to_string(),
        "assets/disabled.psd".to_string(),
    ]);
    let importable_exts = HashSet::from(["gltf".to_string()]);

    retain_importable_queued_paths(&mut pending_imports, &mut retries, &importable_exts);

    assert_eq!(
        pending_imports.pending_paths(),
        BTreeSet::from(["assets/kept.gltf".to_string()])
    );
    assert_eq!(
        retries.merge_if_intersects(vec!["assets/kept.gltf".to_string()]),
        vec!["assets/kept.gltf".to_string()]
    );
    assert!(!note_importable_target(
        &mut pending_imports,
        "assets/disabled.psd",
        &importable_exts,
    ));
    assert!(note_importable_target(
        &mut pending_imports,
        "assets/next.gltf",
        &importable_exts,
    ));
    assert_eq!(
        pending_imports.pending_paths(),
        BTreeSet::from([
            "assets/kept.gltf".to_string(),
            "assets/next.gltf".to_string()
        ])
    );
}
