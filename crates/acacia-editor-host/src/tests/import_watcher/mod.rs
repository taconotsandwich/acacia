use super::*;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acacia_core::AssetId;
use acacia_editor::state::AssetEntry;
use acacia_editor_protocol::assets::AssetChangeKind;
use acacia_import::{ArtifactChange, ArtifactChangeKind, ImportBatchCancellation, ImportOutcome};

use super::test_support::fixture_project_import_service;

mod wakes;

fn exts(list: &[&str]) -> HashSet<String> {
    list.iter().map(|e| e.to_string()).collect()
}

#[test]
fn missing_project_leaves_import_watcher_disabled() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();

    assert!(build_import_watcher(&session).is_none());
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
fn cancellation_retains_the_import_flight_until_terminal_delivery() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::ImportAssets, "Auto-import two assets");
    session.start_job(job_id);
    let other = EditorJobId::from_u64(43);
    let batch = vec!["assets/hero.gltf".to_string(), "assets/hero.png".to_string()];
    let flight = ImportFlight::new(job_id, ImportBatchCancellation::new(), batch.clone());
    let mut in_flight = Some(flight);

    assert!(!in_flight.as_ref().expect("flight").request_cancel(other));
    assert!(in_flight.as_ref().expect("flight").request_cancel(job_id));
    in_flight.as_mut().expect("flight").retain_expanded_sources(&[
        "assets/dependent.scene".to_string(),
        "assets/prerequisite.texture".to_string(),
    ]);
    assert!(in_flight.as_ref().expect("flight").is_cancelled());
    assert_eq!(in_flight.as_ref().expect("flight").job_id, job_id);
    assert_eq!(
        in_flight.as_ref().expect("flight").batch,
        vec![
            "assets/dependent.scene".to_string(),
            "assets/hero.gltf".to_string(),
            "assets/hero.png".to_string(),
            "assets/prerequisite.texture".to_string(),
        ]
    );
    assert_eq!(
        session
            .jobs()
            .iter()
            .find(|job| job.id == job_id)
            .expect("auto-import job")
            .status,
        EditorJobStatus::Running
    );
}

#[test]
fn shutdown_cancels_and_joins_live_import_threads() {
    let job_id = EditorJobId::from_u64(44);
    let cancel = ImportBatchCancellation::new();
    let worker_cancel = cancel.clone();
    let (settled_tx, settled_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        while !worker_cancel.is_cancelled() {
            std::thread::yield_now();
        }
        settled_tx.send(()).expect("report settled worker");
    });
    let mut in_flight = Some(ImportFlight::new(job_id, cancel, vec!["assets/hero.gltf".to_string()]));
    let mut workers = vec![worker];

    cancel_and_join_threads(&mut in_flight, &mut workers);

    settled_rx
        .try_recv()
        .expect("shutdown must wait for the cancelled worker");
    assert!(in_flight.is_none());
    assert!(workers.is_empty());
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
    assert_eq!(classify_event("assets/readme.md", &importable), EventClass::Ignore);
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

#[test]
fn package_manifest_change_refreshes_gltf_extensions() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    std::fs::create_dir_all(project_dir.path().join("assets")).expect("create assets dir");
    let manifest = project_dir.path().join("acacia.toml");
    std::fs::write(
        &manifest,
        "[project]\nname = \"watcher-packages\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-rendering2d\"]\n",
    )
    .expect("write initial project manifest");
    let service = fixture_project_import_service(project_dir.path());
    let mut observed = PackageManifest::read(project_dir.path()).expect("read initial manifest");
    assert!(
        package_manifest_change(project_dir.path(), &mut observed)
            .expect("read unchanged package manifest")
            .is_none()
    );

    std::fs::write(
        &manifest,
        "[project]\nname = \"watcher-packages\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-import-gltf\"]\n",
    )
    .expect("enable glTF package");
    let change = package_manifest_change(project_dir.path(), &mut observed)
        .expect("read package manifest")
        .expect("package manifest changed");
    assert!(change.packages_changed);
    let extensions = reload_importable_extensions(&service).expect("refresh package import extensions");
    assert!(extensions.contains("gltf"));
    assert!(extensions.contains("glb"));

    std::fs::write(
        &manifest,
        "[project]\nname = \"watcher-packages\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-rendering2d\"]\n",
    )
    .expect("disable glTF package");
    let change = package_manifest_change(project_dir.path(), &mut observed)
        .expect("read package manifest")
        .expect("package manifest changed");
    assert!(change.packages_changed);
    let extensions = reload_importable_extensions(&service).expect("refresh package import extensions");
    assert!(!extensions.contains("gltf"));
    assert!(!extensions.contains("glb"));
}

#[test]
fn removed_primary_source_is_not_queued_for_import() {
    let importable = exts(&["gltf"]);

    assert!(event_import_targets("assets/hero.gltf", EventState::Removed, &importable, &BTreeMap::new(),).is_empty());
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
        import_label("Auto-import", &["assets/models/hero.fbx".to_string()]),
        "Auto-import hero.fbx"
    );
    assert_eq!(
        import_label("Auto-import", &["a.fbx".to_string(), "b.png".to_string()]),
        "Auto-import 2 assets"
    );
    let single = vec![ImportOutcome {
        asset_id: acacia_core::AssetId::new(),
        importer_id: "fbx".to_string(),
        source_path: "assets/models/hero.fbx".to_string(),
        executed: true,
        artifacts: Vec::new(),
    }];
    assert_eq!(completed_message(&single, false), "Auto-imported hero.fbx.");
    assert_eq!(completed_message(&single, true), "Imported hero.fbx.");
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
            artifact(ArtifactChangeKind::Removed, removed_subasset, Some("mesh/old")),
            artifact(ArtifactChangeKind::Unchanged, unchanged_subasset, Some("mesh/static")),
        ],
    }];

    let changes = import_outcome_changes(&outcomes);

    assert_eq!(changes.changed_ids().len(), 2);
    assert!(changes.changed_ids().contains(&primary));
    assert!(changes.changed_ids().contains(&added_subasset));
    assert_eq!(changes.removed_ids(), vec![removed_subasset]);
}

#[test]
fn action_digest_diff_reports_changed_added_and_removed_asset_ids() {
    let unchanged = AssetId::new();
    let changed = AssetId::new();
    let removed = AssetId::new();
    let added = AssetId::new();
    let entry = |id: AssetId, digest: &str| {
        AssetEntry::new(id.to_string(), "asset", "acacia.asset.model", "assets/asset.glb")
            .with_import_action_sha256(digest)
    };
    let before = vec![entry(unchanged, "same"), entry(changed, "old"), entry(removed, "old")];
    let after = vec![entry(unchanged, "same"), entry(changed, "new"), entry(added, "new")];

    let changes = imported_asset_changes(&before, &after);

    assert_eq!(changes.changed_ids().len(), 2);
    assert!(changes.changed_ids().contains(&changed));
    assert!(changes.changed_ids().contains(&added));
    assert_eq!(changes.removed_ids(), vec![removed]);
}

#[test]
fn action_tracker_is_idempotent_between_asset_refreshes() {
    let id = AssetId::new();
    let assets = vec![
        AssetEntry::new(id.to_string(), "asset", "acacia.asset.model", "assets/asset.glb")
            .with_import_action_sha256("first"),
    ];
    let mut tracker = ImportedAssetActionTracker::new(&assets);

    assert!(tracker.update(&assets).is_empty());
    let reimported = vec![
        AssetEntry::new(id.to_string(), "asset", "acacia.asset.model", "assets/asset.glb")
            .with_import_action_sha256("second"),
    ];
    assert_eq!(tracker.update(&reimported).changed_ids(), vec![id]);
    assert!(tracker.update(&reimported).is_empty());
}

#[test]
fn asset_change_events_preserve_imports_deletions_and_move_paths() {
    let moved = "5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f001".parse::<AssetId>().unwrap();
    let deleted = "5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f002".parse::<AssetId>().unwrap();
    let imported = "5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f003".parse::<AssetId>().unwrap();
    let entry = |id: AssetId, path: &str, digest: &str| {
        AssetEntry::new(id.to_string(), "asset", "TestAsset", path).with_import_action_sha256(digest)
    };
    let mut tracker = ImportedAssetActionTracker::new(&[
        entry(moved, "assets/old.test", "same"),
        entry(deleted, "assets/gone.test", "gone"),
    ]);
    let changes = tracker.update(&[
        entry(moved, "assets/moved.test", "same"),
        entry(imported, "assets/new.test", "new"),
    ]);

    assert_eq!(
        crate::editor_events::asset_changes_json(&changes),
        serde_json::json!([
            { "kind": "moved", "asset": moved.to_string(), "path": "assets/moved.test", "oldPath": "assets/old.test" },
            { "kind": "deleted", "asset": deleted.to_string(), "path": "assets/gone.test", "oldPath": null },
            { "kind": "imported", "asset": imported.to_string(), "path": "assets/new.test", "oldPath": null },
        ])
    );
}

#[test]
fn a_moved_reimport_keeps_both_changes_and_refreshes_the_asset_once() {
    let id = AssetId::new();
    let entry = |path: &str, digest: &str| {
        AssetEntry::new(id.to_string(), "asset", "TestAsset", path).with_import_action_sha256(digest)
    };
    let mut tracker = ImportedAssetActionTracker::new(&[entry("assets/old.test", "old")]);
    let after = [entry("assets/new.test", "new")];
    let mut changes = tracker.update(&after);
    changes.extend(ImportedAssetChanges {
        events: vec![AssetChangeEvent::imported(id, "assets/new.test")],
    });
    assert_eq!(changes.events.len(), 2);
    assert_eq!(changes.changed_ids(), [id]);
    assert!(changes.removed_ids().is_empty());
    assert!(
        changes
            .events
            .iter()
            .any(|event| event.kind == AssetChangeKind::Moved && event.old_path.as_deref() == Some("assets/old.test"))
    );
    assert!(
        changes
            .events
            .iter()
            .any(|event| event.kind == AssetChangeKind::Imported)
    );
    assert!(tracker.update(&after).is_empty());
}

#[test]
fn typed_asset_changes_match_the_rust_scripting_data_twin() {
    use acacia_editor_protocol::assets::{AssetChangeEvent as ScriptChange, AssetChanges};
    let id = AssetId::new();
    let events = [ScriptChange {
        kind: AssetChangeKind::Moved,
        asset: id,
        path: "assets/new.test",
        old_path: Some("assets/old.test"),
    }];
    let script = AssetChanges { changes: &events };
    let changes = ImportedAssetChanges {
        events: vec![AssetChangeEvent::moved(
            script.changes[0].asset,
            script.changes[0].path,
            script.changes[0].old_path.unwrap(),
        )],
    };
    assert_eq!(
        crate::editor_events::asset_changes_json(&changes),
        serde_json::json!([
            { "kind": "moved", "asset": id.to_string(), "path": events[0].path, "oldPath": events[0].old_path }
        ])
    );
}

#[test]
fn action_digest_diff_surfaces_a_disappearing_model_subasset_for_refresh() {
    let model_id = AssetId::new();
    let child_id = AssetId::new();
    let before = vec![
        AssetEntry::new(model_id.to_string(), "hero", "acacia.asset.model", "assets/hero.glb")
            .with_import_action_sha256("old-model"),
        AssetEntry::new(
            child_id.to_string(),
            "walk",
            "acacia.animation3d.animationclip3d",
            "assets/hero.glb#animation/1.acaciadata",
        )
        .with_import_action_sha256("old-model"),
    ];
    let after = vec![
        AssetEntry::new(model_id.to_string(), "hero", "acacia.asset.model", "assets/hero.glb")
            .with_import_action_sha256("new-model"),
    ];

    let changes = imported_asset_changes(&before, &after);

    assert_eq!(changes.changed_ids(), vec![model_id]);
    assert_eq!(changes.removed_ids(), vec![child_id]);
    assert_eq!(
        changes
            .events
            .iter()
            .find(|event| event.kind == AssetChangeKind::Deleted)
            .unwrap()
            .path,
        "assets/hero.glb#animation/1.acaciadata"
    );
}

#[test]
fn build_handoff_is_ready_when_idle_and_after_in_flight_import_settles() {
    crate::initialize_editor_registry();
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    std::fs::create_dir_all(project_dir.path().join("assets")).expect("create assets dir");
    std::fs::write(
        project_dir.path().join("acacia.toml"),
        "[project]\nname = \"handoff-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .expect("write project manifest");
    let (mut session, _) = EditorSession::open_project(project_dir.path(), None).expect("open project");
    let mut watcher = build_import_watcher(&session).expect("import watcher");

    let idle = watcher.build_handoff();
    assert!(idle.is_ready(), "an idle watcher handoff must be immediately ready");
    let cancel = acacia_editor::project::BuildCancelHandle::new();
    let worker_cancel = cancel.clone();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = done_tx.send(idle.wait(&worker_cancel));
    });
    match done_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => {
            worker.join().expect("handoff wait thread panicked");
            assert!(result.is_ok(), "{result:?}");
        }
        Err(_) => {
            cancel.cancel();
            let _ = worker.join();
            panic!("idle BuildImportHandoff::wait did not return promptly");
        }
    }

    std::fs::write(project_dir.path().join("assets/late.txt"), b"hello").expect("write asset");
    let release = watcher.hold_test_import(&mut session, "assets/late.txt");
    let busy = watcher.build_handoff();
    assert!(!busy.is_ready(), "an in-flight import must hold the handoff");
    release.send(()).expect("release held import");

    let deadline = Instant::now() + Duration::from_secs(5);
    while !busy.is_ready() {
        assert!(Instant::now() < deadline, "handoff did not become ready after import");
        watcher.advance_build_handoff(&mut session);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(busy.is_ready());
}
