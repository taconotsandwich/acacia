use super::*;
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImporterActionIdentity, ImporterImplementation,
    ImporterSettings, ManifestOutput, ProjectImportWrite, hash_bytes,
};
use acacia_core::AssetId;

#[path = "project_import_refresh.rs"]
mod refresh;
use std::path::Path;

fn publish(project: &Path, target: &ImportTarget, bytes: &[u8]) -> (AssetId, ProjectImportStore) {
    let path = "assets/game.acaciadata";
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write.registry_mut().register_authored_source(path, "GameData").unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join("game.bin");
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let digest = prepared.outputs().next().unwrap().object_sha256().clone();
    write
        .manifest_mut(target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(id, AssetKey::project(path).unwrap(), hash_bytes(bytes)).unwrap(),
                vec![],
                vec![],
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test",
                    "1",
                    "data",
                    "acacia-loader",
                    "test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: "GameData".into(),
                object_sha256: digest,
                dependencies: vec![],
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    (id, write.commit().unwrap())
}

#[test]
fn mounted_imports_resolve_the_selected_target_and_keep_their_published_generation() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::default();
    let (id, _) = publish(project.path(), &target, b"editor data");
    let client = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    publish(project.path(), &client, b"client data");
    let mut server = AssetServer::new();
    mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target.clone(),
    )
    .unwrap();
    assert_eq!(server.key_to_id("project://assets/game.acaciadata"), Some(id));
    assert_eq!(server.type_name_for_id(id).as_deref(), Some("GameData"));
    assert_eq!(server.fetch_raw_bytes(id).unwrap(), b"editor data");

    publish(project.path(), &target, b"edited data");
    assert_eq!(server.fetch_raw_bytes(id).unwrap(), b"editor data");
    let mut next_session = AssetServer::new();
    mount_project_imports(
        &mut next_session,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target,
    )
    .unwrap();
    assert_eq!(next_session.fetch_raw_bytes(id).unwrap(), b"edited data");
}

#[test]
fn mounted_imports_reject_missing_and_corrupt_objects_without_reading_authored_source() {
    for corrupt in [false, true] {
        let project = tempfile::tempdir().unwrap();
        let target = ImportTarget::default();
        let (id, store) = publish(project.path(), &target, b"imported data");
        std::fs::create_dir_all(project.path().join("assets")).unwrap();
        std::fs::write(project.path().join("assets/game.acaciadata"), b"authored source").unwrap();
        let output = store.output_path(&target, id).unwrap().unwrap();
        let mut server = AssetServer::new();
        mount_project_imports(
            &mut server,
            Arc::new(ProjectImportStore::open(project.path()).unwrap()),
            target,
        )
        .unwrap();
        if corrupt {
            std::fs::write(output, b"corrupt").unwrap();
        } else {
            std::fs::remove_file(output).unwrap();
        }
        assert!(server.fetch_raw_bytes(id).is_err());
    }
}

#[test]
fn an_unimported_target_rejects_mounting_without_exposing_another_targets_assets() {
    let project = tempfile::tempdir().unwrap();
    let (id, _) = publish(project.path(), &ImportTarget::default(), b"editor data");
    let mut server = AssetServer::new();
    let target = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    let error = mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target.clone(),
    )
    .expect_err("an absent exact-target manifest must be rejected");
    assert!(error.to_string().contains(&target.cache_key()), "{error}");
    assert!(!server.has_catalog_entry(id));
}

#[test]
fn mounting_rejects_an_uninitialized_store_and_accepts_a_published_empty_manifest() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let mut server = AssetServer::new();
    let error = mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target.clone(),
    )
    .expect_err("a store with no published manifest must be rejected");
    assert!(error.to_string().contains(&target.cache_key()), "{error}");

    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&target);
    write.commit().unwrap();

    mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target,
    )
    .expect("a published empty manifest for the exact target must mount");
}

#[test]
fn mounted_imports_are_served_behind_a_players_data_directory() {
    let project = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let target = ImportTarget::default();
    let (id, _) = publish(project.path(), &target, b"imported data");
    let mut server = AssetServer::new();
    // A player mounts its data directory before anything else, and the
    // directory holds none of the project's imports.
    server.add_provider(crate::LocalProvider::new(data.path()));
    mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target,
    )
    .unwrap();
    assert_eq!(
        server
            .fetch_raw_bytes(id)
            .unwrap_or_else(|error| panic!("the import was not served: {error}")),
        b"imported data"
    );
}

#[test]
fn decode_failures_name_the_published_object_of_each_load_that_did_not_decode() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::default();
    let (id, store) = publish(project.path(), &target, b"written by an older engine");
    let unpublished = AssetId::new();
    let deserialize = |message: &str| alloc::sync::Arc::new(AssetError::Deserialize(message.to_owned()));
    let events = [
        AssetEvent::Failed {
            id,
            error: deserialize("bad header"),
        },
        AssetEvent::ReloadFailed {
            id,
            error: deserialize("bad footer"),
        },
        AssetEvent::Failed {
            id,
            error: alloc::sync::Arc::new(AssetError::NotFound(id.to_string())),
        },
        AssetEvent::Failed {
            id: unpublished,
            error: deserialize("bad header"),
        },
    ];

    let failed = decode_failures(&events, &store, &target);

    let object_sha256 = hash_bytes(b"written by an older engine");
    assert_eq!(
        failed,
        [
            FailedLoad {
                asset_id: id,
                object_sha256: object_sha256.clone(),
                message: AssetError::Deserialize("bad header".to_owned()).to_string(),
            },
            FailedLoad {
                asset_id: id,
                object_sha256,
                message: AssetError::Deserialize("bad footer".to_owned()).to_string(),
            },
        ]
    );
}

#[test]
fn mounted_imports_serve_published_outputs_and_omit_build_only_and_uncompiled_failed() {
    use acacia_asset::{CompiledArtifactRef, CompiledOutput, CompiledOutputState};
    use acacia_core::AssetState;

    struct PlainAsset(Vec<u8>);
    impl acacia_core::Resource for PlainAsset {}
    impl acacia_core::Asset for PlainAsset {
        const TYPE_NAME: &'static str = "PlainAsset";
    }

    struct PlainLoader;
    impl crate::AssetLoader for PlainLoader {
        type Asset = PlainAsset;
        fn load(&self, bytes: &[u8], _: &mut crate::LoadContext) -> Result<PlainAsset, AssetError> {
            Ok(PlainAsset(bytes.to_vec()))
        }
        fn extensions(&self) -> &[&str] {
            &["bin"]
        }
    }

    struct CompiledAsset(String);
    impl acacia_core::Resource for CompiledAsset {}
    impl acacia_core::Asset for CompiledAsset {
        const TYPE_NAME: &'static str = "CompiledAsset";
    }

    struct StrictCompiledLoader;
    impl crate::AssetLoader for StrictCompiledLoader {
        type Asset = CompiledAsset;
        fn load(&self, bytes: &[u8], _: &mut crate::LoadContext) -> Result<CompiledAsset, AssetError> {
            let text = String::from_utf8(bytes.to_vec()).map_err(|e| AssetError::Deserialize(e.to_string()))?;
            if let Some(payload) = text.strip_prefix("COMPILED:") {
                Ok(CompiledAsset(payload.to_owned()))
            } else {
                Err(AssetError::Deserialize(format!("raw uncompiled bytes: {text}")))
            }
        }
        fn extensions(&self) -> &[&str] {
            &["wgsl"]
        }
    }

    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();

    let stage = |write: &ProjectImportWrite, name: &str, bytes: &[u8]| {
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join(name);
        std::fs::write(&staged, bytes).unwrap();
        let prepared = savepoint.prepare(core::slice::from_ref(&staged)).unwrap();
        let digest = prepared.outputs().next().unwrap().object_sha256().clone();
        write.publish_savepoint(prepared).unwrap();
        digest
    };
    let add_raw = |write: &mut ProjectImportWrite, path: &str, type_name: &str, bytes: &[u8]| {
        let id = write.registry_mut().register_authored_source(path, type_name).unwrap();
        let digest = stage(write, &format!("{id}.raw"), bytes);
        write
            .manifest_mut(&target)
            .upsert(ImportRecord {
                action: ImportActionIdentity::new(
                    ImportPrimaryInput::new(id, AssetKey::project(path).unwrap(), hash_bytes(bytes)).unwrap(),
                    vec![],
                    vec![],
                    ImporterSettings::empty(),
                    target.clone(),
                    ImporterActionIdentity::new(
                        "test",
                        "1",
                        "data",
                        "acacia-loader",
                        "test-engine",
                        ImporterImplementation::BuiltIn,
                    )
                    .unwrap(),
                )
                .unwrap(),
                outputs: vec![ManifestOutput {
                    asset_id: id,
                    subasset: None,
                    type_name: type_name.to_owned(),
                    object_sha256: digest.clone(),
                    dependencies: vec![],
                    references: Vec::new(),
                }],
            })
            .unwrap();
        (id, digest)
    };

    let (raw_id, _) = add_raw(&mut write, "assets/plain.bin", "PlainAsset", b"plain-stage1");
    let (ready_id, ready_raw) = add_raw(&mut write, "assets/ready.wgsl", "CompiledAsset", b"raw-ready");
    let (build_only_id, build_only_raw) = add_raw(&mut write, "assets/include.wgsl", "CompiledAsset", b"raw-include");
    let (failed_no_good_id, failed_no_good_raw) =
        add_raw(&mut write, "assets/broken.wgsl", "CompiledAsset", b"raw-broken");
    let (failed_with_good_id, failed_with_good_raw) =
        add_raw(&mut write, "assets/regressed.wgsl", "CompiledAsset", b"raw-regressed");

    let ready_compiled = stage(&write, "ready.compiled", b"COMPILED:ready-v1");
    let last_good_compiled = stage(&write, "regressed.compiled", b"COMPILED:last-good-v1");

    write
        .manifest_mut(&target)
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: ready_id,
                    type_name: "CompiledAsset".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: ready_compiled.clone(),
                        dependencies: vec![raw_id],
                        input_sha256: ready_raw,
                    },
                },
                CompiledOutput {
                    asset_id: build_only_id,
                    type_name: "CompiledAsset".to_owned(),
                    state: CompiledOutputState::BuildOnly {
                        input_sha256: build_only_raw,
                    },
                },
                CompiledOutput {
                    asset_id: failed_no_good_id,
                    type_name: "CompiledAsset".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/broken.wgsl".to_owned(),
                        message: "syntax error".to_owned(),
                        input_sha256: failed_no_good_raw,
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: failed_with_good_id,
                    type_name: "CompiledAsset".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/regressed.wgsl".to_owned(),
                        message: "type mismatch".to_owned(),
                        input_sha256: failed_with_good_raw,
                        last_good: Some(CompiledArtifactRef {
                            object_sha256: last_good_compiled,
                            dependencies: vec![ready_id],
                        }),
                    },
                },
            ],
            None,
        )
        .unwrap();
    let store = Arc::new(write.commit().unwrap());

    let mut server = AssetServer::new();
    server.register_loader(PlainLoader);
    server.register_loader(StrictCompiledLoader);
    mount_project_imports(&mut server, store.clone(), target.clone()).unwrap();

    assert_eq!(server.fetch_raw_bytes(raw_id).unwrap(), b"plain-stage1");
    assert_eq!(server.fetch_raw_bytes(ready_id).unwrap(), b"COMPILED:ready-v1");
    assert_eq!(server.dependencies_of(ready_id), vec![raw_id]);
    assert_eq!(
        server.fetch_raw_bytes(failed_with_good_id).unwrap(),
        b"COMPILED:last-good-v1"
    );
    assert_eq!(server.dependencies_of(failed_with_good_id), vec![ready_id]);

    let raw_handle = server.load::<PlainAsset>(raw_id);
    let ready_handle = server.load::<CompiledAsset>(ready_id);
    let last_good_handle = server.load::<CompiledAsset>(failed_with_good_id);
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if raw_handle.state() == AssetState::Loaded
            && ready_handle.state() == AssetState::Loaded
            && last_good_handle.state() == AssetState::Loaded
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "published assets did not settle");
        std::thread::yield_now();
    }
    assert_eq!(raw_handle.get().unwrap().0, b"plain-stage1");
    assert_eq!(ready_handle.get().unwrap().0, "ready-v1");
    assert_eq!(last_good_handle.get().unwrap().0, "last-good-v1");
    server.drain_events();

    assert!(!server.has_catalog_entry(build_only_id));
    assert!(server.key_to_id("project://assets/include.wgsl").is_none());
    assert!(matches!(
        server.fetch_raw_bytes(build_only_id),
        Err(AssetError::NotFound(_))
    ));

    assert!(!server.has_catalog_entry(failed_no_good_id));
    assert!(server.key_to_id("project://assets/broken.wgsl").is_none());
    assert!(matches!(
        server.fetch_raw_bytes(failed_no_good_id),
        Err(AssetError::NotFound(_))
    ));

    // Loading BuildOnly or uncompiled Failed assets fails with NotFound, never Deserialize.
    let build_only_handle = server.load::<CompiledAsset>(build_only_id);
    let failed_handle = server.load::<CompiledAsset>(failed_no_good_id);
    assert_eq!(build_only_handle.state(), AssetState::Failed);
    assert_eq!(failed_handle.state(), AssetState::Failed);
    let events = server.drain_events();
    assert!(!events.is_empty());
    assert!(
        events.iter().all(|event| !matches!(
            event,
            AssetEvent::Failed { error, .. } if matches!(**error, AssetError::Deserialize(_))
        )),
        "compile failures must never surface as AssetError::Deserialize: {events:?}"
    );
    assert!(decode_failures(&events, &store, &target).is_empty());

    // A decode failure on a Ready compiled asset points at the compiled object's digest.
    let ready_events = [AssetEvent::Failed {
        id: ready_id,
        error: Arc::new(AssetError::Deserialize("corrupt compiled payload".to_owned())),
    }];
    let reported = decode_failures(&ready_events, &store, &target);
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0].asset_id, ready_id);
    assert_eq!(reported[0].object_sha256, ready_compiled);
}
