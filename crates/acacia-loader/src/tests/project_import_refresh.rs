use super::*;
use crate::{AssetLoader, Handle, LoadContext};
use acacia_core::AssetState;
use core::time::Duration;
use std::time::Instant;

struct GameData(String);
impl acacia_core::Resource for GameData {}
impl acacia_core::Asset for GameData {
    const TYPE_NAME: &'static str = "GameData";
}

struct GameLoader;
impl AssetLoader for GameLoader {
    type Asset = GameData;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<GameData, AssetError> {
        Ok(GameData(String::from_utf8(bytes.to_vec()).unwrap()))
    }
    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn mount(server: &mut AssetServer, project: &Path) {
    mount_project_imports(
        server,
        Arc::new(ProjectImportStore::open(project).unwrap()),
        ImportTarget::editor(),
    )
    .unwrap();
}

fn settle(server: &AssetServer, handle: &Handle<GameData>, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if !server.has_pending_import_refreshes() && handle.get().is_some_and(|data| data.0 == expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "state={:?} error={:?}",
            handle.state(),
            handle.error()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn remove_output(project: &Path) {
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    write.remove_source_records(&AssetKey::project("assets/game.acaciadata").unwrap());
    write.commit().unwrap();
}

#[test]
fn replacing_imports_updates_shared_handles_and_retires_deleted_catalog_entries() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let (id, _) = publish(project.path(), &target, b"first");
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    mount(&mut server, project.path());
    let handle = server.load::<GameData>(id);
    settle(&server, &handle, "first");

    for value in ["second", "third"] {
        publish(project.path(), &target, value.as_bytes());
        mount(&mut server, project.path());
        settle(&server, &handle, value);
    }
    assert!(
        server
            .drain_events()
            .iter()
            .any(|event| matches!(event, crate::AssetEvent::Reloaded { id: reloaded } if *reloaded == id))
    );

    remove_output(project.path());
    mount(&mut server, project.path());
    assert!(!server.has_catalog_entry(id));
    assert!(server.key_to_id("project://assets/game.acaciadata").is_none());
    assert!(server.fetch_raw_bytes(id).is_err());
    assert_eq!(handle.state(), AssetState::Missing);
    assert!(handle.get().is_none());

    publish(project.path(), &target, b"restored");
    mount(&mut server, project.path());
    settle(&server, &handle, "restored");
}

#[test]
fn mounting_imports_recovers_a_handle_that_previously_had_no_catalog() {
    let project = tempfile::tempdir().unwrap();
    let (id, _) = publish(project.path(), &ImportTarget::editor(), b"available");
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    let handle = server.load::<GameData>(id);
    assert_eq!(handle.state(), AssetState::Failed);
    mount(&mut server, project.path());
    settle(&server, &handle, "available");
    assert!(handle.error().is_none());
}

#[cfg(feature = "async-loading")]
#[test]
fn replacing_imports_during_a_load_cannot_restore_the_old_generation() {
    use core::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, mpsc};
    struct BlockOnce {
        first: AtomicBool,
        started: mpsc::Sender<()>,
        resume: Mutex<mpsc::Receiver<()>>,
    }
    impl AssetLoader for BlockOnce {
        type Asset = GameData;
        fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<GameData, AssetError> {
            if self.first.swap(false, Ordering::SeqCst) {
                self.started.send(()).unwrap();
                self.resume
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }
            GameLoader.load(bytes, ctx)
        }
        fn extensions(&self) -> &[&str] {
            &["acaciadata"]
        }
    }
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let (id, _) = publish(project.path(), &target, b"old");
    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let mut server = AssetServer::new();
    server.register_loader(BlockOnce {
        first: AtomicBool::new(true),
        started: started_tx,
        resume: Mutex::new(resume_rx),
    });
    mount(&mut server, project.path());
    let handle = server.load::<GameData>(id);
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    remove_output(project.path());
    mount(&mut server, project.path());
    publish(project.path(), &target, b"new");
    mount(&mut server, project.path());
    server.process_dependencies();
    assert!(handle.get().is_none());
    resume_tx.send(()).unwrap();
    settle(&server, &handle, "new");
}

struct DepGameLoader;
impl AssetLoader for DepGameLoader {
    type Asset = GameData;
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<GameData, AssetError> {
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        if let Some((dep_str, value)) = text.split_once('|') {
            ctx.add_dependency(dep_str.parse::<AssetId>().unwrap());
            Ok(GameData(value.to_string()))
        } else {
            Ok(GameData(text))
        }
    }
    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn publish_records(project: &Path, target: &ImportTarget, records: &[(&str, &str, &[u8], &[AssetId])]) -> Vec<AssetId> {
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let mut staged_paths = Vec::with_capacity(records.len());
    let mut ids = Vec::with_capacity(records.len());
    for (index, (path, type_name, bytes, _)) in records.iter().enumerate() {
        let id = write.registry_mut().register_authored_source(path, *type_name).unwrap();
        let staged = savepoint.output_dir().join(format!("item-{index}.bin"));
        std::fs::write(&staged, bytes).unwrap();
        staged_paths.push(staged);
        ids.push(id);
    }
    let prepared = savepoint.prepare(&staged_paths).unwrap();
    let digests: Vec<_> = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect();
    for ((id, digest), (path, type_name, bytes, deps)) in ids.iter().copied().zip(digests).zip(records.iter()) {
        let asset_dependencies: Vec<_> = deps
            .iter()
            .copied()
            .map(|dep| acacia_asset::ImportAssetDependency::new(dep, None, Vec::new()).unwrap())
            .collect();
        write
            .manifest_mut(target)
            .upsert(ImportRecord {
                action: ImportActionIdentity::new(
                    ImportPrimaryInput::new(id, AssetKey::project(*path).unwrap(), hash_bytes(bytes)).unwrap(),
                    vec![],
                    asset_dependencies,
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
                    type_name: (*type_name).into(),
                    object_sha256: digest,
                    dependencies: deps.to_vec(),
                    references: Vec::new(),
                }],
            })
            .unwrap();
    }
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    ids
}

fn settle_all(server: &AssetServer, expected: &[(&Handle<GameData>, &str)]) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        server.process_dependencies();
        let ready = !server.has_loads_in_flight()
            && !server.has_pending_import_refreshes()
            && expected
                .iter()
                .all(|(handle, value)| handle.get().is_some_and(|data| data.0 == *value));
        if ready {
            return;
        }
        assert!(Instant::now() < deadline, "assets did not settle");
        std::thread::yield_now();
    }
}

/// Publish game data that depends on a material, which no loader reads, and
/// answer the ids of both.
fn publish_game_with_material(project: &Path, bytes: &[u8]) -> [AssetId; 2] {
    let target = ImportTarget::editor();
    let material: (&str, &str, &[u8], &[AssetId]) = ("assets/stone.acaciadata", "Material", b"stone", &[]);
    let stone = publish_records(project, &target, &[material])[0];
    let dependencies = [stone];
    let game = ("assets/game.acaciadata", "GameData", bytes, dependencies.as_slice());
    publish_records(project, &target, &[material, game]).try_into().unwrap()
}

#[test]
fn every_mount_leaves_out_the_dependencies_the_server_drops() {
    let project = tempfile::tempdir().unwrap();
    let [_, game] = publish_game_with_material(project.path(), b"first");
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    server.set_dropped_dependencies(|asset, dependency| (asset, dependency) == ("GameData", "Material"));
    mount(&mut server, project.path());
    assert_eq!(server.dependencies_of(game), []);
    let handle = server.load::<GameData>(game);
    settle(&server, &handle, "first");

    publish_game_with_material(project.path(), b"second");
    mount(&mut server, project.path());
    assert_eq!(server.dependencies_of(game), []);
    settle(&server, &handle, "second");
}

#[test]
fn a_dependency_the_server_does_not_drop_still_needs_a_loader() {
    let project = tempfile::tempdir().unwrap();
    let [stone, game] = publish_game_with_material(project.path(), b"first");
    let mut unset = AssetServer::new();
    let mut other_pair = AssetServer::new();
    other_pair.set_dropped_dependencies(|asset, dependency| (asset, dependency) == ("Material", "GameData"));
    for server in [&mut unset, &mut other_pair] {
        server.register_loader(GameLoader);
        mount(server, project.path());
        assert_eq!(server.dependencies_of(game), [stone]);
        let handle = server.load::<GameData>(game);
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.state() == AssetState::Loading {
            assert!(Instant::now() < deadline, "the load did not end");
            server.process_dependencies();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            matches!(handle.error().as_deref(), Some(AssetError::NoLoader(_))),
            "{:?}",
            handle.error()
        );
    }
}

#[test]
#[should_panic(expected = "call set_dropped_dependencies before the first mount_project_imports")]
fn dropped_dependencies_do_not_change_once_imports_are_mounted() {
    let project = tempfile::tempdir().unwrap();
    publish_game_with_material(project.path(), b"first");
    let mut server = AssetServer::new();
    mount(&mut server, project.path());
    server.set_dropped_dependencies(|_, _| true);
}

#[test]
fn direct_requests_for_dropped_asset_types_return_not_found_while_dependencies_keep_no_loader() {
    let project = tempfile::tempdir().unwrap();
    let [stone, game] = publish_game_with_material(project.path(), b"first");
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    server.set_dropped_asset_types(|type_name| type_name == "Material");
    mount(&mut server, project.path());

    assert!(server.has_catalog_entry(stone));
    assert_eq!(server.dependencies_of(game), [stone]);
    assert!(matches!(server.load_by_id_untyped(stone), Err(AssetError::NotFound(_))));
    assert!(matches!(
        server.load_by_key_untyped("project://assets/stone.acaciadata"),
        Err(AssetError::NotFound(_))
    ));
    assert!(matches!(
        server.load_key::<GameData>("project://assets/stone.acaciadata"),
        Err(AssetError::NotFound(_))
    ));
    assert!(matches!(server.fetch_raw_bytes(stone), Err(AssetError::NotFound(_))));
    let typed = server.load::<GameData>(stone);
    assert!(matches!(typed.error().as_deref(), Some(AssetError::NotFound(_))));
    let retried = server.retry::<GameData>(stone);
    assert!(matches!(retried.error().as_deref(), Some(AssetError::NotFound(_))));

    let handle = server.load::<GameData>(game);
    let deadline = Instant::now() + Duration::from_secs(5);
    while handle.state() == AssetState::Loading {
        assert!(Instant::now() < deadline, "the load did not end");
        server.process_dependencies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        matches!(handle.error().as_deref(), Some(AssetError::NoLoader(msg)) if msg.contains("Material")),
        "{:?}",
        handle.error()
    );
}

#[test]
#[should_panic(expected = "call set_dropped_asset_types before the first mount_project_imports")]
fn dropped_asset_types_do_not_change_once_imports_are_mounted() {
    let project = tempfile::tempdir().unwrap();
    publish_game_with_material(project.path(), b"first");
    let mut server = AssetServer::new();
    mount(&mut server, project.path());
    server.set_dropped_asset_types(|_| true);
}

#[test]
fn import_refreshes_reload_dependencies_before_dependents() {
    for catalog_deps in [true, false] {
        for trial in 0..8 {
            let project = tempfile::tempdir().unwrap();
            let target = ImportTarget::editor();
            let shader_path = format!("assets/shader_{trial}.acaciadata");
            let mat_shader_path = format!("assets/mat_shader_{trial}.acaciadata");
            let mat_inst_path = format!("assets/mat_inst_{trial}.acaciadata");

            let ids = publish_records(
                project.path(),
                &target,
                &[
                    (&shader_path, "GameData", b"shader-v1", &[]),
                    (&mat_shader_path, "GameData", b"mat-shader-v1", &[]),
                    (&mat_inst_path, "GameData", b"mat-inst-v1", &[]),
                ],
            );
            let [shader_id, mat_shader_id, mat_inst_id] = [ids[0], ids[1], ids[2]];

            let mat_shader_v1 = if catalog_deps {
                "mat-shader-v1".to_string()
            } else {
                format!("{shader_id}|mat-shader-v1")
            };
            let mat_inst_v1 = if catalog_deps {
                "mat-inst-v1".to_string()
            } else {
                format!("{mat_shader_id}|mat-inst-v1")
            };
            let shader_dep = if catalog_deps { &[shader_id][..] } else { &[] };
            let mat_shader_dep = if catalog_deps { &[mat_shader_id][..] } else { &[] };
            publish_records(
                project.path(),
                &target,
                &[
                    (&shader_path, "GameData", b"shader-v1", &[]),
                    (&mat_shader_path, "GameData", mat_shader_v1.as_bytes(), shader_dep),
                    (&mat_inst_path, "GameData", mat_inst_v1.as_bytes(), mat_shader_dep),
                ],
            );

            let mut server = AssetServer::new();
            server.register_loader(DepGameLoader);
            mount(&mut server, project.path());
            let mat_inst = server.load::<GameData>(mat_inst_id);
            let mat_shader = server.load::<GameData>(mat_shader_id);
            let shader = server.load::<GameData>(shader_id);
            settle_all(
                &server,
                &[
                    (&shader, "shader-v1"),
                    (&mat_shader, "mat-shader-v1"),
                    (&mat_inst, "mat-inst-v1"),
                ],
            );
            server.drain_events();

            let mat_shader_v2 = if catalog_deps {
                "mat-shader-v2".to_string()
            } else {
                format!("{shader_id}|mat-shader-v2")
            };
            let mat_inst_v2 = if catalog_deps {
                "mat-inst-v2".to_string()
            } else {
                format!("{mat_shader_id}|mat-inst-v2")
            };
            publish_records(
                project.path(),
                &target,
                &[
                    (&shader_path, "GameData", b"shader-v2", &[]),
                    (&mat_shader_path, "GameData", mat_shader_v2.as_bytes(), shader_dep),
                    (&mat_inst_path, "GameData", mat_inst_v2.as_bytes(), mat_shader_dep),
                ],
            );
            mount(&mut server, project.path());
            settle_all(
                &server,
                &[
                    (&shader, "shader-v2"),
                    (&mat_shader, "mat-shader-v2"),
                    (&mat_inst, "mat-inst-v2"),
                ],
            );

            let reloaded: Vec<AssetId> = server
                .drain_events()
                .into_iter()
                .filter_map(|event| match event {
                    crate::AssetEvent::Reloaded { id } => Some(id),
                    _ => None,
                })
                .collect();
            assert_eq!(
                reloaded,
                vec![shader_id, mat_shader_id, mat_inst_id],
                "catalog_deps={catalog_deps}, trial={trial}: dependencies must reload before dependents"
            );
        }
    }
}

#[test]
fn import_refreshes_terminate_when_reloaded_assets_form_a_dependency_cycle() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let ids = publish_records(
        project.path(),
        &target,
        &[
            ("assets/a.acaciadata", "GameData", b"a-v1", &[]),
            ("assets/b.acaciadata", "GameData", b"b-v1", &[]),
        ],
    );
    let [a_id, b_id] = [ids[0], ids[1]];

    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    mount(&mut server, project.path());
    let a = server.load::<GameData>(a_id);
    let b = server.load::<GameData>(b_id);
    settle_all(&server, &[(&a, "a-v1"), (&b, "b-v1")]);

    publish_records(
        project.path(),
        &target,
        &[
            ("assets/a.acaciadata", "GameData", b"a-v2", &[b_id]),
            ("assets/b.acaciadata", "GameData", b"b-v2", &[a_id]),
        ],
    );
    mount(&mut server, project.path());
    settle_all(&server, &[(&a, "a-v2"), (&b, "b-v2")]);
}

#[cfg(feature = "async-loading")]
struct IncludeData;
#[cfg(feature = "async-loading")]
impl acacia_core::Resource for IncludeData {}
#[cfg(feature = "async-loading")]
impl acacia_core::Asset for IncludeData {
    const TYPE_NAME: &'static str = "IncludeData";
}

#[cfg(feature = "async-loading")]
struct BlockingIncludeLoader {
    started: std::sync::mpsc::Sender<()>,
    resume: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

#[cfg(feature = "async-loading")]
impl AssetLoader for BlockingIncludeLoader {
    type Asset = IncludeData;
    fn load(&self, _: &[u8], _: &mut LoadContext) -> Result<IncludeData, AssetError> {
        self.started.send(()).unwrap();
        self.resume
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        Ok(IncludeData)
    }
    fn extensions(&self) -> &[&str] {
        &["wgsl"]
    }
}

#[cfg(feature = "async-loading")]
#[test]
fn import_refreshes_defer_dependents_while_a_dependency_reload_is_parked() {
    use std::sync::{Mutex, mpsc};

    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let ids = publish_records(
        project.path(),
        &target,
        &[
            ("assets/shader.acaciadata", "GameData", b"shader-v1", &[]),
            ("assets/mat_shader.acaciadata", "GameData", b"mat-shader-v1", &[]),
            ("assets/mat_inst.acaciadata", "GameData", b"mat-inst-v1", &[]),
        ],
    );
    let [shader_id, mat_shader_id, mat_inst_id] = [ids[0], ids[1], ids[2]];
    publish_records(
        project.path(),
        &target,
        &[
            ("assets/shader.acaciadata", "GameData", b"shader-v1", &[]),
            (
                "assets/mat_shader.acaciadata",
                "GameData",
                b"mat-shader-v1",
                &[shader_id],
            ),
            (
                "assets/mat_inst.acaciadata",
                "GameData",
                b"mat-inst-v1",
                &[mat_shader_id],
            ),
        ],
    );

    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    server.register_loader(BlockingIncludeLoader {
        started: started_tx,
        resume: Mutex::new(resume_rx),
    });
    mount(&mut server, project.path());
    let mat_inst = server.load::<GameData>(mat_inst_id);
    let mat_shader = server.load::<GameData>(mat_shader_id);
    let shader = server.load::<GameData>(shader_id);
    settle_all(
        &server,
        &[
            (&shader, "shader-v1"),
            (&mat_shader, "mat-shader-v1"),
            (&mat_inst, "mat-inst-v1"),
        ],
    );
    server.drain_events();

    let include_id = {
        let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
        let id = write
            .registry_mut()
            .register_authored_source("assets/include.wgsl", "IncludeData")
            .unwrap();
        write.commit().unwrap();
        id
    };
    publish_records(
        project.path(),
        &target,
        &[
            ("assets/include.wgsl", "IncludeData", b"include-v2", &[]),
            ("assets/shader.acaciadata", "GameData", b"shader-v2", &[include_id]),
            (
                "assets/mat_shader.acaciadata",
                "GameData",
                b"mat-shader-v2",
                &[shader_id],
            ),
            (
                "assets/mat_inst.acaciadata",
                "GameData",
                b"mat-inst-v2",
                &[mat_shader_id],
            ),
        ],
    );
    mount(&mut server, project.path());
    server.process_dependencies();
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();

    // While shader's reload waits on the blocked include dependency, neither its
    // direct dependent nor its transitive dependent may swap to v2.
    server.process_dependencies();
    assert!(server.has_pending_import_refreshes());
    assert_eq!(shader.get().unwrap().0, "shader-v1");
    assert_eq!(mat_shader.get().unwrap().0, "mat-shader-v1");
    assert_eq!(mat_inst.get().unwrap().0, "mat-inst-v1");
    let premature_reloads: Vec<_> = server
        .drain_events()
        .into_iter()
        .filter(|event| matches!(event, crate::AssetEvent::Reloaded { .. }))
        .collect();
    assert!(
        premature_reloads.is_empty(),
        "dependents reloaded before parked dependency completed: {premature_reloads:?}"
    );

    resume_tx.send(()).unwrap();
    settle_all(
        &server,
        &[
            (&shader, "shader-v2"),
            (&mat_shader, "mat-shader-v2"),
            (&mat_inst, "mat-inst-v2"),
        ],
    );
    let reloaded: Vec<AssetId> = server
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            crate::AssetEvent::Reloaded { id } => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(reloaded, vec![shader_id, mat_shader_id, mat_inst_id]);
}

#[cfg(feature = "async-loading")]
#[test]
fn import_refreshes_reload_unrelated_assets_while_another_asset_is_parked() {
    use std::sync::{Mutex, mpsc};

    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let ids = publish_records(
        project.path(),
        &target,
        &[
            ("assets/blocked.acaciadata", "GameData", b"blocked-v1", &[]),
            ("assets/unrelated.acaciadata", "GameData", b"unrelated-v1", &[]),
        ],
    );
    let [blocked_id, unrelated_id] = [ids[0], ids[1]];

    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    server.register_loader(BlockingIncludeLoader {
        started: started_tx,
        resume: Mutex::new(resume_rx),
    });
    mount(&mut server, project.path());
    let blocked = server.load::<GameData>(blocked_id);
    let unrelated = server.load::<GameData>(unrelated_id);
    settle_all(&server, &[(&blocked, "blocked-v1"), (&unrelated, "unrelated-v1")]);
    server.drain_events();

    let include_id = {
        let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
        let id = write
            .registry_mut()
            .register_authored_source("assets/include.wgsl", "IncludeData")
            .unwrap();
        write.commit().unwrap();
        id
    };
    publish_records(
        project.path(),
        &target,
        &[
            ("assets/include.wgsl", "IncludeData", b"include-v2", &[]),
            ("assets/blocked.acaciadata", "GameData", b"blocked-v2", &[include_id]),
        ],
    );
    mount(&mut server, project.path());
    server.process_dependencies();
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();

    // Update an unrelated asset while `blocked` stays parked in pending_completions.
    publish_records(
        project.path(),
        &target,
        &[("assets/unrelated.acaciadata", "GameData", b"unrelated-v2", &[])],
    );
    mount(&mut server, project.path());
    server.process_dependencies();

    assert_eq!(
        unrelated.get().unwrap().0,
        "unrelated-v2",
        "unrelated refresh must not be blocked by another parked reload"
    );
    assert_eq!(blocked.get().unwrap().0, "blocked-v1");

    resume_tx.send(()).unwrap();
    settle_all(&server, &[(&blocked, "blocked-v2"), (&unrelated, "unrelated-v2")]);
}

#[test]
fn compiled_output_transitions_refresh_appear_and_mark_missing_dependencies_first() {
    use acacia_asset::{CompiledArtifactRef, CompiledOutput, CompiledOutputState, Sha256Digest};

    let stage_bytes = |write: &ProjectImportWrite, name: &str, bytes: &[u8]| -> Sha256Digest {
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join(name);
        std::fs::write(&staged, bytes).unwrap();
        let prepared = savepoint.prepare(core::slice::from_ref(&staged)).unwrap();
        let digest = prepared.outputs().next().unwrap().object_sha256().clone();
        write.publish_savepoint(prepared).unwrap();
        digest
    };

    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();

    // Stage 1 raw records stay identical across every generation below; only compiled outputs change.
    let ids = publish_records(
        project.path(),
        &target,
        &[
            ("assets/shader.acaciadata", "GameData", b"raw-shader", &[]),
            ("assets/mat_shader.acaciadata", "GameData", b"raw-mat-shader", &[]),
            ("assets/mat_inst.acaciadata", "GameData", b"raw-mat-inst", &[]),
            ("assets/broken.acaciadata", "GameData", b"raw-broken", &[]),
        ],
    );
    let [shader_id, mat_shader_id, mat_inst_id, broken_id] = [ids[0], ids[1], ids[2], ids[3]];

    let commit_compiled = |build: &dyn Fn(&ProjectImportWrite) -> Vec<(AssetId, CompiledOutputState)>| {
        let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
        let outputs = build(&write)
            .into_iter()
            .map(|(asset_id, state)| CompiledOutput {
                asset_id,
                type_name: "GameData".to_owned(),
                state,
            })
            .collect();
        write.manifest_mut(&target).set_compiled_outputs(outputs, None).unwrap();
        write.commit().unwrap();
    };

    commit_compiled(&|write| {
        let shader_v1 = stage_bytes(write, "shader-v1.bin", b"shader-v1");
        let mat_shader_v1 = stage_bytes(write, "mat-shader-v1.bin", b"mat-shader-v1");
        let mat_inst_v1 = stage_bytes(write, "mat-inst-v1.bin", b"mat-inst-v1");
        vec![
            (
                shader_id,
                CompiledOutputState::Ready {
                    object_sha256: shader_v1,
                    dependencies: vec![],
                    input_sha256: hash_bytes(b"raw-shader"),
                },
            ),
            (
                mat_shader_id,
                CompiledOutputState::Ready {
                    object_sha256: mat_shader_v1,
                    dependencies: vec![shader_id],
                    input_sha256: hash_bytes(b"raw-mat-shader"),
                },
            ),
            (
                mat_inst_id,
                CompiledOutputState::Ready {
                    object_sha256: mat_inst_v1,
                    dependencies: vec![mat_shader_id],
                    input_sha256: hash_bytes(b"raw-mat-inst"),
                },
            ),
            (
                broken_id,
                CompiledOutputState::Failed {
                    source_path: "assets/broken.acaciadata".to_owned(),
                    message: "initial compile error".to_owned(),
                    input_sha256: hash_bytes(b"raw-broken"),
                    last_good: None,
                },
            ),
        ]
    });

    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    mount(&mut server, project.path());

    let mat_inst = server.load::<GameData>(mat_inst_id);
    let mat_shader = server.load::<GameData>(mat_shader_id);
    let shader = server.load::<GameData>(shader_id);
    let broken = server.load::<GameData>(broken_id);
    settle_all(
        &server,
        &[
            (&shader, "shader-v1"),
            (&mat_shader, "mat-shader-v1"),
            (&mat_inst, "mat-inst-v1"),
        ],
    );
    assert_eq!(broken.state(), AssetState::Failed);
    server.drain_events();

    // Update compiled outputs and make the previously failed asset appear as Ready.
    let shader_v2 = hash_bytes(b"shader-v2");
    let broken_ready = hash_bytes(b"broken-fixed");
    commit_compiled(&|write| {
        let s = stage_bytes(write, "shader-v2.bin", b"shader-v2");
        let ms = stage_bytes(write, "mat-shader-v2.bin", b"mat-shader-v2");
        let mi = stage_bytes(write, "mat-inst-v2.bin", b"mat-inst-v2");
        let br = stage_bytes(write, "broken-ready.bin", b"broken-fixed");
        vec![
            (
                shader_id,
                CompiledOutputState::Ready {
                    object_sha256: s,
                    dependencies: vec![],
                    input_sha256: hash_bytes(b"raw-shader-v2"),
                },
            ),
            (
                mat_shader_id,
                CompiledOutputState::Ready {
                    object_sha256: ms,
                    dependencies: vec![shader_id],
                    input_sha256: hash_bytes(b"raw-mat-shader-v2"),
                },
            ),
            (
                mat_inst_id,
                CompiledOutputState::Ready {
                    object_sha256: mi,
                    dependencies: vec![mat_shader_id],
                    input_sha256: hash_bytes(b"raw-mat-inst-v2"),
                },
            ),
            (
                broken_id,
                CompiledOutputState::Ready {
                    object_sha256: br,
                    dependencies: vec![],
                    input_sha256: hash_bytes(b"raw-broken-fixed"),
                },
            ),
        ]
    });
    mount(&mut server, project.path());
    settle_all(
        &server,
        &[
            (&shader, "shader-v2"),
            (&mat_shader, "mat-shader-v2"),
            (&mat_inst, "mat-inst-v2"),
            (&broken, "broken-fixed"),
        ],
    );
    let reloaded: Vec<AssetId> = server
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            crate::AssetEvent::Reloaded { id } => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(reloaded, vec![shader_id, mat_shader_id, mat_inst_id]);

    // Compatible last_good keeps the handle live without reloading;
    // uncompiled Failed and BuildOnly mark handles Missing.
    commit_compiled(&|_write| {
        vec![
            (
                shader_id,
                CompiledOutputState::Failed {
                    source_path: "assets/shader.acaciadata".to_owned(),
                    message: "typo while editing".to_owned(),
                    input_sha256: hash_bytes(b"raw-shader-v3"),
                    last_good: Some(CompiledArtifactRef {
                        object_sha256: shader_v2.clone(),
                        dependencies: vec![],
                    }),
                },
            ),
            (
                mat_shader_id,
                CompiledOutputState::Failed {
                    source_path: "assets/mat_shader.acaciadata".to_owned(),
                    message: "incompatible shader digest".to_owned(),
                    input_sha256: hash_bytes(b"raw-mat-shader-v3"),
                    last_good: None,
                },
            ),
            (
                mat_inst_id,
                CompiledOutputState::BuildOnly {
                    input_sha256: hash_bytes(b"raw-mat-inst-v3"),
                },
            ),
            (
                broken_id,
                CompiledOutputState::Ready {
                    object_sha256: broken_ready.clone(),
                    dependencies: vec![],
                    input_sha256: hash_bytes(b"raw-broken-fixed"),
                },
            ),
        ]
    });
    mount(&mut server, project.path());
    server.process_dependencies();
    assert_eq!(shader.state(), AssetState::Loaded);
    assert_eq!(shader.get().unwrap().0, "shader-v2");
    assert_eq!(mat_shader.state(), AssetState::Missing);
    assert!(mat_shader.get().is_none());
    assert!(!server.has_catalog_entry(mat_shader_id));
    assert_eq!(mat_inst.state(), AssetState::Missing);
    assert!(mat_inst.get().is_none());
    assert!(!server.has_catalog_entry(mat_inst_id));
    let events = server.drain_events();
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, crate::AssetEvent::Reloaded { id } if *id == shader_id)),
        "unchanged last_good must not trigger a redundant reload: {events:?}"
    );

    // Recover the Missing handles once compiled outputs reappear.
    commit_compiled(&|write| {
        let ms = stage_bytes(write, "mat-shader-v3.bin", b"mat-shader-v3");
        let mi = stage_bytes(write, "mat-inst-v3.bin", b"mat-inst-v3");
        vec![
            (
                shader_id,
                CompiledOutputState::Ready {
                    object_sha256: shader_v2.clone(),
                    dependencies: vec![],
                    input_sha256: hash_bytes(b"raw-shader-v4"),
                },
            ),
            (
                mat_shader_id,
                CompiledOutputState::Ready {
                    object_sha256: ms,
                    dependencies: vec![shader_id],
                    input_sha256: hash_bytes(b"raw-mat-shader-v4"),
                },
            ),
            (
                mat_inst_id,
                CompiledOutputState::Ready {
                    object_sha256: mi,
                    dependencies: vec![mat_shader_id],
                    input_sha256: hash_bytes(b"raw-mat-inst-v4"),
                },
            ),
            (
                broken_id,
                CompiledOutputState::Ready {
                    object_sha256: broken_ready.clone(),
                    dependencies: vec![],
                    input_sha256: hash_bytes(b"raw-broken-fixed"),
                },
            ),
        ]
    });
    mount(&mut server, project.path());
    settle_all(
        &server,
        &[
            (&shader, "shader-v2"),
            (&mat_shader, "mat-shader-v3"),
            (&mat_inst, "mat-inst-v3"),
            (&broken, "broken-fixed"),
        ],
    );
}
