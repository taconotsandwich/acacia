use super::*;

use std::collections::HashMap;
use std::path::PathBuf;

use acacia_core::AssetId;
use acacia_editor::project::{
    ProjectArtifactChange, ProjectArtifactChangeKind, ProjectImportOutcome,
};
use acacia_editor::state::AssetEntry;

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
    let refreshed = HashMap::from([(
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
    let refreshed = HashMap::from([(path, vec![owner])]);

    assert!(deferred.resolve_after_refresh(&refreshed).is_empty());
}

#[test]
fn deferred_dependency_events_remain_until_a_successful_refresh() {
    let path = "assets/models/missing.bin".to_string();
    let owner = "assets/model.gltf".to_string();
    let mut deferred = DeferredDependencyEvents::default();
    deferred.defer_paths([path.clone()], &BTreeSet::new());
    let mut current = HashMap::new();

    assert_eq!(
        apply_dependency_index_refresh(
            &mut current,
            &mut deferred,
            Err("temporary refresh failure".to_string()),
        ),
        Err("temporary refresh failure".to_string())
    );

    let refreshed = HashMap::from([(path, vec![owner.clone()])]);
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
    let dependency_index = HashMap::from([(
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
    let dependency_index = HashMap::from([(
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

#[test]
fn analyzer_index_routes_every_sidecar_kind_without_extension_rules() {
    let importable = exts(&["wav", "png", "fbx", "gltf", "glb", "obj", "aseprite"]);
    let cases = [
        ("assets/music.wav.audioimport", "assets/music.wav"),
        ("assets/hero.png.spriteimport", "assets/hero.png"),
        ("assets/height.png.terrainimport", "assets/height.png"),
        ("assets/hero.fbximport", "assets/hero.fbx"),
        ("assets/scene.gltfimport", "assets/scene.gltf"),
        ("assets/prop.objimport", "assets/prop.obj"),
        (
            "assets/character.aseprite.asepriteimport",
            "assets/character.aseprite",
        ),
    ];
    let dependency_index = cases
        .iter()
        .map(|(sidecar, owner)| ((*sidecar).to_string(), vec![(*owner).to_string()]))
        .collect();

    for (sidecar, owner) in cases {
        assert_eq!(classify_event(sidecar, &importable), EventClass::Ignore);
        assert_eq!(
            event_import_targets(sidecar, EventState::Present, &importable, &dependency_index,),
            vec![owner.to_string()]
        );
        assert_eq!(
            event_import_targets(sidecar, EventState::Removed, &importable, &dependency_index,),
            vec![owner.to_string()]
        );
    }
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn package_manifest_change_refreshes_aseprite_extensions() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    std::fs::create_dir_all(project_dir.path().join("assets")).expect("create assets dir");
    let manifest = project_dir.path().join("acacia.toml");
    std::fs::write(
        &manifest,
        "[engine.packages]\nenabled = [\"acacia-render2d\"]\n",
    )
    .expect("write initial project manifest");
    let initial = std::fs::read(&manifest).expect("read initial manifest");
    assert!(
        importable_extensions_if_packages_changed(project_dir.path(), &initial)
            .expect("unchanged package manifest")
            .is_none()
    );

    std::fs::write(
        &manifest,
        "[engine.packages]\nenabled = [\"acacia-import-aseprite\"]\n",
    )
    .expect("enable Aseprite package");
    let (enabled_manifest, extensions) =
        importable_extensions_if_packages_changed(project_dir.path(), &initial)
            .expect("refresh package import extensions")
            .expect("package manifest changed");
    assert!(extensions.contains("ase"));
    assert!(extensions.contains("aseprite"));

    std::fs::write(
        &manifest,
        "[engine.packages]\nenabled = [\"acacia-render2d\"]\n",
    )
    .expect("disable Aseprite package");
    let (_, extensions) =
        importable_extensions_if_packages_changed(project_dir.path(), &enabled_manifest)
            .expect("refresh package import extensions")
            .expect("package manifest changed");
    assert!(!extensions.contains("ase"));
    assert!(!extensions.contains("aseprite"));
}

#[test]
fn project_analyzers_index_missing_generic_sidecars() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    std::fs::write(
        project_dir.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-audio\", \"acacia-terrain\", \"acacia-import-gltf\", \"acacia-import-fbx\", \"acacia-import-obj\"]\n",
    )
    .expect("write project manifest");
    let assets_dir = project_dir.path().join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    for source in [
        "MUSIC.WAV",
        "hero.png",
        "scene.gltf",
        "character.fbx",
        "prop.obj",
    ] {
        std::fs::write(assets_dir.join(source), []).expect("write source");
    }

    let index = acacia_editor::project::project_import_dependency_index(project_dir.path())
        .expect("build project dependency index");

    for (sidecar, owner) in [
        ("assets/MUSIC.WAV.audioimport", "assets/MUSIC.WAV"),
        ("assets/hero.png.spriteimport", "assets/hero.png"),
        ("assets/hero.png.terrainimport", "assets/hero.png"),
        ("assets/scene.gltfimport", "assets/scene.gltf"),
        ("assets/character.fbximport", "assets/character.fbx"),
        ("assets/prop.objimport", "assets/prop.obj"),
    ] {
        assert_eq!(
            index.get(sidecar),
            Some(&vec![owner.to_string()]),
            "missing analyzer owner for {sidecar}"
        );
    }
}

#[test]
fn removed_primary_source_is_not_queued_for_import() {
    let importable = exts(&["gltf"]);

    assert!(event_import_targets(
        "assets/hero.gltf",
        EventState::Removed,
        &importable,
        &HashMap::new(),
    )
    .is_empty());
}

#[test]
fn classify_ignores_cache_registry_temp_and_hidden() {
    let importable = exts(&["fbx", "png"]);
    for ignored in [
        "assets/.acacia-cache/imports/desktop/x.bin", // hidden cache dir
        "assets/hero.fbx.tmp",                        // editor temp
        "assets/hero.fbx~",                           // scratch
        "assets/.hidden.fbx",                         // dotfile
        "assets.registry",                            // registry artifact
        "assets/.DS_Store",                           // hidden OS file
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
    let single = vec![ProjectImportOutcome {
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
    let artifact = |kind, asset_id, subasset: Option<&str>| ProjectArtifactChange {
        kind,
        asset_id,
        subasset: subasset.map(str::to_string),
        type_name: "TestAsset".to_string(),
        output_path: PathBuf::from(format!("/cache/{asset_id}.asset")),
        output_hash: "hash".to_string(),
        dependencies: Vec::new(),
    };
    let outcomes = vec![ProjectImportOutcome {
        asset_id: primary,
        importer_id: "test".to_string(),
        source_path: "assets/model.test".to_string(),
        executed: true,
        artifacts: vec![
            artifact(ProjectArtifactChangeKind::Updated, primary, None),
            artifact(
                ProjectArtifactChangeKind::Added,
                added_subasset,
                Some("mesh/body"),
            ),
            artifact(
                ProjectArtifactChangeKind::Removed,
                removed_subasset,
                Some("mesh/old"),
            ),
            artifact(
                ProjectArtifactChangeKind::Unchanged,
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
fn fingerprint_diff_reports_changed_added_and_removed_asset_ids() {
    let unchanged = AssetId::new();
    let changed = AssetId::new();
    let removed = AssetId::new();
    let added = AssetId::new();
    let entry = |id: AssetId, fingerprint: &str| {
        AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
            .with_import_fingerprint(fingerprint)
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
fn fingerprint_tracker_is_idempotent_between_asset_refreshes() {
    let id = AssetId::new();
    let assets = vec![
        AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
            .with_import_fingerprint("first"),
    ];
    let mut tracker = ImportedAssetFingerprintTracker::new(&assets);

    assert!(tracker.update(&assets).is_empty());
    let reimported = vec![
        AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
            .with_import_fingerprint("second"),
    ];
    assert_eq!(tracker.update(&reimported).changed, vec![id]);
    assert!(tracker.update(&reimported).is_empty());
}

#[test]
fn fingerprint_diff_surfaces_a_disappearing_model_subasset_for_refresh() {
    let model_id = AssetId::new();
    let child_id = AssetId::new();
    let before = vec![
        AssetEntry::new(model_id.to_string(), "hero", "Model", "assets/hero.glb")
            .with_import_fingerprint("old-model"),
        AssetEntry::new(
            child_id.to_string(),
            "walk",
            "AnimationClip3D",
            "assets/hero.glb#animation/1.animclip",
        )
        .with_import_fingerprint("old-model"),
    ];
    let after = vec![
        AssetEntry::new(model_id.to_string(), "hero", "Model", "assets/hero.glb")
            .with_import_fingerprint("new-model"),
    ];

    let changes = imported_asset_changes(&before, &after);

    assert_eq!(changes.changed, vec![model_id]);
    assert_eq!(changes.removed, vec![child_id]);
}
