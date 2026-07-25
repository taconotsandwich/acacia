use super::*;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_editor::state::AssetEntry;
use acacia_import::{ArtifactChange, ArtifactChangeKind, ImportOutcome};

use super::test_support::fixture_project_import_service;

fn exts(list: &[&str]) -> HashSet<String> {
    list.iter().map(|e| e.to_string()).collect()
}

#[test]
fn worker_reaping_joins_only_finished_threads() {
    let finished = std::thread::spawn(|| {});
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let active = std::thread::spawn(move || {
        let _ = release_rx.recv();
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while !finished.is_finished() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(finished.is_finished());

    let mut workers = vec![finished, active];
    assert_eq!(reap_finished_threads(&mut workers), 1);
    assert_eq!(workers.len(), 1);

    release_tx.send(()).expect("release active worker");
    let deadline = Instant::now() + Duration::from_secs(2);
    while !workers[0].is_finished() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(reap_finished_threads(&mut workers), 1);
    assert!(workers.is_empty());
}

#[test]
fn cancellation_stops_before_the_next_batch_item() {
    let cancel = AtomicBool::new(false);
    let mut visited = Vec::new();

    let cancelled = visit_until_cancelled(&[1, 2, 3], &cancel, |item| {
        visited.push(*item);
        cancel.store(true, Ordering::SeqCst);
    });

    assert!(cancelled);
    assert_eq!(visited, vec![1]);
}

fn published_generation_count(project_dir: &Path) -> usize {
    let generations = acacia_asset::ProjectImportStore::open(project_dir)
        .expect("open project import store")
        .root()
        .join("generations");
    std::fs::read_dir(generations).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .count()
    })
}

#[test]
fn changed_file_batch_publishes_once_and_keeps_per_file_results() {
    let project = tempfile::tempdir().expect("create project temp dir");
    let project_dir = project.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"watcher-batch\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n",
    )
    .expect("write project manifest");
    let assets = project_dir.join("assets");
    std::fs::create_dir_all(&assets).expect("create assets directory");
    std::fs::write(assets.join("first.txt"), "first").expect("write first source");
    std::fs::write(assets.join("unsupported.binpack"), "unsupported")
        .expect("write unsupported source");
    std::fs::write(assets.join("second.txt"), "second").expect("write second source");
    std::fs::write(assets.join("query-only.txt"), "query-only")
        .expect("write unbatched query source");

    let service = fixture_project_import_service(project_dir);
    let before_generations = published_generation_count(project_dir);
    let (tx, rx) = std::sync::mpsc::channel();
    let job_id = EditorJobId::from_u64(45);
    let worker = spawn_import_worker(
        tx,
        job_id,
        service.clone(),
        Arc::new(AtomicBool::new(false)),
        vec![
            "assets/first.txt".to_string(),
            "assets/unsupported.binpack".to_string(),
            "assets/second.txt".to_string(),
        ],
    );

    match rx
        .recv_timeout(Duration::from_secs(5))
        .expect("receive worker start")
    {
        ImportWorkerMessage::Started {
            job_id: started_job,
            count,
        } => {
            assert_eq!(started_job, job_id);
            assert_eq!(count, 3);
        }
        _ => panic!("worker must report its start before completion"),
    }
    let (outcomes, failures, dependency_index, cancelled) = match rx
        .recv_timeout(Duration::from_secs(5))
        .expect("receive worker completion")
    {
        ImportWorkerMessage::Completed {
            job_id: completed_job,
            outcomes,
            failures,
            dependency_index,
            cancelled,
        } => {
            assert_eq!(completed_job, job_id);
            (outcomes, failures, dependency_index, cancelled)
        }
        ImportWorkerMessage::Failed { error, .. } => panic!("batch failed: {error}"),
        _ => panic!("worker must finish with one terminal batch message"),
    };
    worker.join().expect("join import worker");

    assert!(!cancelled);
    assert!(dependency_index.is_ok());
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["first.txt", "second.txt"]
    );
    assert_eq!(failures.len(), 1);
    assert!(failures[0]
        .to_string()
        .contains("assets/unsupported.binpack"));
    assert_eq!(
        published_generation_count(project_dir),
        before_generations + 1
    );

    let store =
        acacia_asset::ProjectImportStore::open(project_dir).expect("open published generation");
    assert!(store
        .registry()
        .lookup_by_path("assets/first.txt")
        .is_some());
    assert!(store
        .registry()
        .lookup_by_path("assets/second.txt")
        .is_some());
    assert!(store
        .registry()
        .lookup_by_path("assets/unsupported.binpack")
        .is_none());
    assert!(store
        .registry()
        .lookup_by_path("assets/query-only.txt")
        .is_none());
}

#[test]
fn cancellation_retains_the_import_flight_until_terminal_delivery() {
    let job_id = EditorJobId::from_u64(42);
    let other = EditorJobId::from_u64(43);
    let flight = ImportFlight {
        job_id,
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let in_flight = Some(flight);

    assert!(!in_flight.as_ref().expect("flight").request_cancel(other));
    assert!(in_flight.as_ref().expect("flight").request_cancel(job_id));
    assert!(in_flight.as_ref().expect("flight").is_cancelled());
    assert_eq!(in_flight.as_ref().expect("flight").job_id, job_id);
}

#[test]
fn shutdown_cancels_and_joins_live_import_threads() {
    let job_id = EditorJobId::from_u64(44);
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (settled_tx, settled_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        while !worker_cancel.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        settled_tx.send(()).expect("report settled worker");
    });
    let mut in_flight = Some(ImportFlight { job_id, cancel });
    let mut workers = vec![worker];

    cancel_and_join_threads(&mut in_flight, &mut workers);

    settled_rx
        .try_recv()
        .expect("shutdown must wait for the cancelled worker");
    assert!(in_flight.is_none());
    assert!(workers.is_empty());
}

#[test]
fn debounce_collapses_burst_after_quiescence() {
    let mut debouncer = ImportDebouncer::new(Duration::from_millis(400));
    let t0 = Instant::now();
    for name in ["assets/a.fbx", "assets/b.png", "assets/c.gltf"] {
        debouncer.note(name.to_string(), t0);
    }
    // Not yet quiescent: nothing to import.
    assert_eq!(
        debouncer.next_batch(t0 + Duration::from_millis(200), false),
        None
    );
    // Quiescent: the whole burst becomes one sorted batch.
    assert_eq!(
        debouncer.next_batch(t0 + Duration::from_millis(400), false),
        Some(vec![
            "assets/a.fbx".to_string(),
            "assets/b.png".to_string(),
            "assets/c.gltf".to_string(),
        ])
    );
    // Drained: nothing left.
    assert_eq!(
        debouncer.next_batch(t0 + Duration::from_millis(800), false),
        None
    );
}

#[test]
fn debounce_resets_on_repeated_events() {
    let mut debouncer = ImportDebouncer::new(Duration::from_millis(400));
    let t0 = Instant::now();
    debouncer.note("assets/a.fbx".to_string(), t0);
    // A second event resets the quiescence clock.
    debouncer.note("assets/a.fbx".to_string(), t0 + Duration::from_millis(300));
    // 400ms after the *first* event is only 100ms after the last: not ready.
    assert_eq!(
        debouncer.next_batch(t0 + Duration::from_millis(400), false),
        None
    );
    // 400ms after the last event: ready.
    assert_eq!(
        debouncer.next_batch(t0 + Duration::from_millis(700), false),
        Some(vec!["assets/a.fbx".to_string()])
    );
}

#[test]
fn in_flight_worker_queues_batch_instead_of_spawning_second() {
    let mut debouncer = ImportDebouncer::new(Duration::from_millis(400));
    let t0 = Instant::now();
    debouncer.note("assets/a.fbx".to_string(), t0);
    let later = t0 + Duration::from_millis(400);
    // A worker is already in flight: the quiescent path is withheld...
    assert_eq!(debouncer.next_batch(later, true), None);
    // ...and stays pending, so once the slot frees it is picked up.
    assert_eq!(
        debouncer.next_batch(later, false),
        Some(vec!["assets/a.fbx".to_string()])
    );
}

#[test]
fn deferred_dependency_events_replay_only_unhandled_owners() {
    let path = "assets/models/shared.bin".to_string();
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths(
        [path.clone()],
        &BTreeSet::from(["assets/a.gltf".to_string()]),
    );
    let refreshed = BTreeMap::from([(
        path,
        vec!["assets/a.gltf".to_string(), "assets/b.gltf".to_string()],
    )]);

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
    deferred.defer_paths([path.clone()], &BTreeSet::new());
    deferred.note_later_targets(&BTreeSet::from([owner.clone()]));
    let refreshed = BTreeMap::from([(path, vec![owner])]);

    assert!(deferred.resolve_after_refresh(&refreshed).is_empty());
}

#[test]
fn deferred_dependency_events_remain_until_a_successful_refresh() {
    let path = "assets/models/missing.bin".to_string();
    let owner = "assets/model.gltf".to_string();
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths([path.clone()], &BTreeSet::new());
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
fn classify_fires_for_importable_extensions() {
    let importable = exts(&["fbx", "gltf", "glb", "obj", "png"]);
    assert_eq!(
        classify_event("assets/hero.fbx", &importable),
        EventClass::Import("assets/hero.fbx".to_string())
    );
    assert_eq!(
        classify_event("assets/textures/skin.PNG", &importable),
        EventClass::Import("assets/textures/skin.PNG".to_string())
    );
    // No importer for `.md`.
    assert_eq!(
        classify_event("assets/readme.md", &importable),
        EventClass::Ignore
    );
}

#[test]
fn external_input_events_reimport_every_owner() {
    let importable = exts(&["gltf", "obj"]);
    let dependency_index = BTreeMap::from([(
        "assets/models/shared.bin".to_string(),
        vec![
            "assets/models/hero.gltf".to_string(),
            "assets/models/prop.obj".to_string(),
        ],
    )]);
    let expected = vec![
        "assets/models/hero.gltf".to_string(),
        "assets/models/prop.obj".to_string(),
    ];

    assert_eq!(
        event_import_targets(
            "assets/models/shared.bin",
            EventState::Present,
            &importable,
            &dependency_index,
        ),
        expected
    );
    assert_eq!(
        event_import_targets(
            "assets/models/shared.bin",
            EventState::Removed,
            &importable,
            &dependency_index,
        ),
        expected
    );
}

#[test]
fn importable_external_input_reimports_itself_and_owners() {
    let importable = exts(&["gltf", "png"]);
    let dependency_index = BTreeMap::from([(
        "assets/textures/hero.png".to_string(),
        vec!["assets/models/hero.gltf".to_string()],
    )]);

    assert_eq!(
        event_import_targets(
            "assets/textures/hero.png",
            EventState::Present,
            &importable,
            &dependency_index,
        ),
        vec![
            "assets/models/hero.gltf".to_string(),
            "assets/textures/hero.png".to_string(),
        ]
    );
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn package_manifest_change_refreshes_aseprite_extensions() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    std::fs::create_dir_all(project_dir.path().join("assets")).expect("create assets dir");
    let manifest = project_dir.path().join("acacia.toml");
    std::fs::write(
        &manifest,
        "[project]\nname = \"watcher-packages\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-render2d\"]\n",
    )
    .expect("write initial project manifest");
    let service = fixture_project_import_service(project_dir.path());
    let mut observed = std::fs::read(&manifest).expect("read initial manifest");
    assert!(
        importable_extensions_if_packages_changed(&service, project_dir.path(), &mut observed)
            .expect("unchanged package manifest")
            .is_none()
    );

    std::fs::write(
        &manifest,
        "[project]\nname = \"watcher-packages\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-import-aseprite\"]\n",
    )
    .expect("enable Aseprite package");
    let extensions =
        importable_extensions_if_packages_changed(&service, project_dir.path(), &mut observed)
            .expect("refresh package import extensions")
            .expect("package manifest changed");
    assert!(extensions.contains("ase"));
    assert!(extensions.contains("aseprite"));

    std::fs::write(
        &manifest,
        "[project]\nname = \"watcher-packages\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-render2d\"]\n",
    )
    .expect("disable Aseprite package");
    let extensions =
        importable_extensions_if_packages_changed(&service, project_dir.path(), &mut observed)
            .expect("refresh package import extensions")
            .expect("package manifest changed");
    assert!(!extensions.contains("ase"));
    assert!(!extensions.contains("aseprite"));
}

#[test]
fn removed_primary_source_is_not_queued_for_import() {
    let importable = exts(&["gltf"]);

    assert!(event_import_targets(
        "assets/hero.gltf",
        EventState::Removed,
        &importable,
        &BTreeMap::new(),
    )
    .is_empty());
}

#[test]
fn classify_ignores_hidden_and_editor_scratch_paths() {
    let importable = exts(&["fbx", "png"]);
    for ignored in [
        "assets/.editor/imports/x.bin", // hidden directory
        "assets/hero.fbx.tmp",          // editor temp
        "assets/hero.fbx~",             // scratch
        "assets/.hidden.fbx",           // dotfile
        "assets/import-state.registry", // generated registry extension
        "assets/.DS_Store",             // hidden OS file
    ] {
        assert_eq!(
            classify_event(ignored, &importable),
            EventClass::Ignore,
            "expected {ignored} to be ignored"
        );
    }
}

#[test]
fn labels_and_messages_read_naturally() {
    assert_eq!(
        auto_import_label(&["assets/models/hero.fbx".to_string()]),
        "Auto-import hero.fbx"
    );
    assert_eq!(
        auto_import_label(&["a.fbx".to_string(), "b.png".to_string()]),
        "Auto-import 2 assets"
    );
    let single = vec![ImportOutcome {
        asset_id: acacia_core::AssetId::new(),
        importer_id: "fbx".to_string(),
        source_path: "assets/models/hero.fbx".to_string(),
        executed: true,
        artifacts: Vec::new(),
    }];
    assert_eq!(completed_message(&single), "Auto-imported hero.fbx.");
}

#[test]
fn import_outcomes_report_every_changed_and_removed_artifact() {
    let primary = AssetId::new();
    let added_subasset = AssetId::new();
    let removed_subasset = AssetId::new();
    let unchanged_subasset = AssetId::new();
    let artifact = |kind, asset_id: AssetId, subasset: Option<&str>| {
        let object_sha256 = acacia_asset::hash_bytes(asset_id.to_string().as_bytes());
        ArtifactChange {
            kind,
            asset_id,
            subasset: subasset.map(str::to_string),
            type_name: "TestAsset".to_string(),
            output_path: PathBuf::from("/opaque/test-output"),
            object_sha256,
            dependencies: Vec::new(),
        }
    };
    let outcomes = vec![ImportOutcome {
        asset_id: primary,
        importer_id: "test".to_string(),
        source_path: "assets/model.test".to_string(),
        executed: true,
        artifacts: vec![
            artifact(ArtifactChangeKind::Updated, primary, None),
            artifact(ArtifactChangeKind::Added, added_subasset, Some("mesh/body")),
            artifact(
                ArtifactChangeKind::Removed,
                removed_subasset,
                Some("mesh/old"),
            ),
            artifact(
                ArtifactChangeKind::Unchanged,
                unchanged_subasset,
                Some("mesh/static"),
            ),
        ],
    }];

    let changes = import_outcome_changes(&outcomes);

    assert_eq!(changes.changed.len(), 2);
    assert!(changes.changed.contains(&primary));
    assert!(changes.changed.contains(&added_subasset));
    assert_eq!(changes.removed, vec![removed_subasset]);
}

#[test]
fn action_digest_diff_reports_changed_added_and_removed_asset_ids() {
    let unchanged = AssetId::new();
    let changed = AssetId::new();
    let removed = AssetId::new();
    let added = AssetId::new();
    let entry = |id: AssetId, digest: &str| {
        AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
            .with_import_action_sha256(digest)
    };
    let before = vec![
        entry(unchanged, "same"),
        entry(changed, "old"),
        entry(removed, "old"),
    ];
    let after = vec![
        entry(unchanged, "same"),
        entry(changed, "new"),
        entry(added, "new"),
    ];

    let changes = imported_asset_changes(&before, &after);

    assert_eq!(changes.changed.len(), 2);
    assert!(changes.changed.contains(&changed));
    assert!(changes.changed.contains(&added));
    assert_eq!(changes.removed, vec![removed]);
}

#[test]
fn action_tracker_is_idempotent_between_asset_refreshes() {
    let id = AssetId::new();
    let assets = vec![
        AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
            .with_import_action_sha256("first"),
    ];
    let mut tracker = ImportedAssetActionTracker::new(&assets);

    assert!(tracker.update(&assets).is_empty());
    let reimported = vec![
        AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
            .with_import_action_sha256("second"),
    ];
    assert_eq!(tracker.update(&reimported).changed, vec![id]);
    assert!(tracker.update(&reimported).is_empty());
}

#[test]
fn action_digest_diff_surfaces_a_disappearing_model_subasset_for_refresh() {
    let model_id = AssetId::new();
    let child_id = AssetId::new();
    let before = vec![
        AssetEntry::new(model_id.to_string(), "hero", "Model", "assets/hero.glb")
            .with_import_action_sha256("old-model"),
        AssetEntry::new(
            child_id.to_string(),
            "walk",
            "AnimationClip3D",
            "assets/hero.glb#animation/1.animclip",
        )
        .with_import_action_sha256("old-model"),
    ];
    let after = vec![
        AssetEntry::new(model_id.to_string(), "hero", "Model", "assets/hero.glb")
            .with_import_action_sha256("new-model"),
    ];

    let changes = imported_asset_changes(&before, &after);

    assert_eq!(changes.changed, vec![model_id]);
    assert_eq!(changes.removed, vec![child_id]);
}
