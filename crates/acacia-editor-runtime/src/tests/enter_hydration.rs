use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use super::*;

#[test]
fn play_app_frames_complete_assets_with_loaded_dependencies() {
    crate::initialize_editor_registry();
    use acacia_core::AssetState;
    use acacia_loader::{AssetServer, BinaryCatalog, Bytes, BytesLoader, CatalogEntry, GroupDescriptor, GroupId};

    for scripting in [false, true] {
        let mut app = if scripting {
            RuntimePlayBackend::build_scripting_app()
        } else {
            RuntimePlayBackend::build_app()
        };
        let parent = AssetId::new();
        let child = AssetId::new();
        let group = GroupDescriptor {
            id: GroupId(0),
            file: "dependency-fixture".into(),
            compression: acacia_core::PackCompression::None,
            always_loaded: false,
        };
        let entries = [parent, child].map(|id| CatalogEntry {
            asset_id: id,
            type_name: "acacia.loader.bytes".into(),
            content_group: group.id,
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: if id == parent { vec![child] } else { Vec::new() },
            keys: vec![format!("project://assets/dependency-fixture/{id}.bytes")],
            labels: Vec::new(),
        });
        let (parent_handle, child_handle) = {
            let mut server = app.world.resource_mut::<AssetServer>();
            // Register explicitly so this checks frame processing even when
            // the app has only a bare server with no loader plugin installed.
            server.register_loader(BytesLoader);
            server.add_catalog(BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &[group]).unwrap()).unwrap());
            let child = server.load_from_bytes::<Bytes>(child, b"child");
            let parent = server.load_from_bytes::<Bytes>(parent, b"parent");
            (parent, child)
        };
        assert_eq!(child_handle.state(), AssetState::Loaded);
        assert_eq!(parent_handle.state(), AssetState::Loading);
        app.update();
        assert_eq!(parent_handle.state(), AssetState::Loaded, "scripting={scripting}");
        assert_eq!(parent_handle.get().unwrap().bytes(), b"parent");
        app.shutdown().unwrap();
    }
}

#[test]
fn enter_loads_world_and_reports_logs() {
    let project = no_package_project();
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);

    let result = backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    assert!(backend.is_active());
    assert_eq!(result.frame, 0);
    assert!(result.logs.iter().any(|log| log.message.contains("loaded")));

    // The freshly loaded world reads back at the authored height.
    let readback = backend.snapshot().unwrap();
    assert!((node_y(&readback) - 10.0).abs() < 1e-4);
}

#[test]
fn enter_reports_the_player_settings_target_frame_rate() {
    let world = node_world_at(10.0);
    let unpaced = tempfile::tempdir().unwrap();
    write_test_manifest(unpaced.path(), &[], "");
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, unpaced.path())).unwrap();
    assert_eq!(backend.target_frame_rate(), None, "no authored rate, no pace");
    backend.exit().unwrap();

    let paced = tempfile::tempdir().unwrap();
    write_test_manifest(paced.path(), &[], "");
    write_test_setting(
        paced.path(),
        "settings/player/player.acaciadata",
        "target_frame_rate = 30\n",
    );
    backend.enter(PlaySessionStart::new(&world, paced.path())).unwrap();
    assert_eq!(backend.target_frame_rate(), Some(30));
    backend.exit().unwrap();
    assert_eq!(backend.target_frame_rate(), None, "a closed session has no pace");
}

/// Play leaves out the testing settings, as the built player does: only the
/// test runner reads them, and the project's other settings still load.
#[test]
fn enter_plays_a_project_that_has_testing_settings() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    write_test_setting(
        project.path(),
        "settings/project/testing.acaciadata",
        "json_report = \"ci/results.json\"\n",
    );
    write_test_setting(
        project.path(),
        "settings/player/player.acaciadata",
        "target_frame_rate = 30\n",
    );
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    assert_eq!(backend.target_frame_rate(), Some(30));
    backend.exit().unwrap();
}

/// The game reads the window its project describes, as in the player, on the
/// screen the Game View gives it.
#[cfg(feature = "presentation")]
#[test]
fn enter_describes_the_games_window_from_the_projects_settings() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "[project]\n");
    write_test_setting(
        project.path(),
        "settings/player/player.acaciadata",
        "default_width = 1280\nfullscreen_mode = \"borderless\"\npresent_mode = \"mailbox\"\n",
    );
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .set_viewport(PlayViewport {
            width: 640,
            height: 360,
            scale_factor: 1.0,
            focused: true,
        })
        .unwrap();
    backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .unwrap();

    let state = backend
        .session
        .as_ref()
        .unwrap()
        .app
        .world
        .resource::<acacia_window::WindowState>();
    assert_eq!(state.title, "test-project");
    assert_eq!(state.fullscreen, acacia_app::WindowMode::Borderless);
    assert_eq!(state.present_mode, acacia_app::PresentMode::Mailbox);
    assert_eq!((state.width, state.height), (640, 360));
}

#[test]
fn enter_loads_multi_root_world() {
    let project = no_package_project();
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new(&[]);

    let result = backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

    assert_eq!(result.frame, 0);
    assert!(result.logs.iter().any(|log| log.message.contains("loaded 2 entities")));
    let readback = backend.snapshot().unwrap();
    assert_eq!(readback.nodes.iter().filter(|node| node.parent.is_none()).count(), 2);
}

#[test]
fn enter_hydrates_authored_classification_settings_at_play_start() {
    use acacia_ecs::layers::{PhysicsLayerNames, RenderLayerNames};
    let project = no_package_project();
    let settings_dir = project.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("render_layers.acaciadata"),
        "layer_names = \"Default,Gameplay,,UI\"\n",
    )
    .unwrap();
    std::fs::write(
        settings_dir.join("collision.acaciadata"),
        "layer_names = \"Default,Enemy\"\n[presets.Player]\nmembership = 1\nmask = 2\n",
    )
    .unwrap();
    std::fs::write(settings_dir.join("tags.acaciadata"), "tags = [\"Enemy.Boss\"]\n").unwrap();
    let mut world = node_world_at(10.0);
    let tagged_id = world.nodes[0].id;
    let tag_key = acacia_api_desc::DescriptorKey::new("acacia.core.Tags").unwrap();
    world.nodes[0].components.remove(&tag_key.descriptor_id().to_string());
    let tags: acacia_binary::Table = toml::from_str("names = [\"Enemy.Boss\"]").unwrap();
    world.nodes[0]
        .components
        .insert("Tags".into(), acacia_binary::Value::Table(tags));
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    let world = &backend.session.as_ref().unwrap().app.world;
    let tag = world
        .resource::<acacia_ecs::TagRegistry>()
        .resolve("Enemy.Boss")
        .unwrap();
    let entity = world.lookup_by_id(tagged_id).unwrap();
    assert!(world.get_component::<acacia_ecs::Tags>(entity).unwrap().has_tag(tag));
    assert_eq!(world.resource::<RenderLayerNames>().get(1), Some("Gameplay"));
    assert_eq!(world.resource::<RenderLayerNames>().get(3), Some("UI"));
    assert_eq!(world.resource::<PhysicsLayerNames>().get(1), Some("Enemy"));
    assert_eq!(
        world.resource::<acacia_app::CollisionSettings>().presets()["Player"],
        acacia_ecs::CollisionFilter { membership: 1, mask: 2 }
    );
}

#[test]
fn enter_without_settings_dir_keeps_default_layers() {
    use acacia_ecs::layers::RenderLayerNames;

    // No settings/project/ at all: play still starts and the world keeps the
    // default layer names (the hydration call is a no-op for a missing dir).
    let project = no_package_project();
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

    let world = &backend.session.as_ref().unwrap().app.world;
    let names = world.resource::<RenderLayerNames>();
    assert_eq!(names.get(0), Some("Default"));
    assert_eq!(names.get(1), None);
}

/// A plain 3D root node with no components, built by hand so the fixture does
/// not depend on which engine packages a play app happens to register.
fn plain_3d_node_file(name: &str) -> NodeFile {
    use acacia_node::{NodeData, NodeHeader, NodeSettings, TransformData3D};

    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: name.to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: name.into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

/// Publish `source` as the packed `#node.acacia` subasset of an imported model
/// at `model_path`, exactly as the model importer does: a primary Model output
/// plus a Node subasset output, both recorded in the project import manifest.
fn publish_imported_node_subasset(project: &Path, model_path: &str, source: &NodeFile) -> String {
    use acacia_asset::{
        AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
        ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore,
        hash_bytes,
    };

    let source_id = acacia_core::AssetId::new();
    let subasset_id = acacia_core::AssetId::subasset(source_id, "node.acacia");
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = {FIXTURE_REGISTRY_SCHEMA}\n\n[[assets]]\nid = \"{source_id}\"\npath = \"{model_path}\"\nkey = \"project://{model_path}\"\ntype_name = \"acacia.asset.model\"\n\n[assets.importer]\nimporter_id = \"test-model\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"{model_path}#node.acacia\"\nkey = \"project://{model_path}#node.acacia\"\ntype_name = \"acacia.node.nodeasset\"\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged_primary = savepoint.output_dir().join(format!("{source_id}.bin"));
    std::fs::write(&staged_primary, b"model payload").unwrap();
    let staged_subasset = savepoint.output_dir().join(format!("{subasset_id}.bin"));
    std::fs::write(
        &staged_subasset,
        acacia_node::binary::write::write_binary(source).unwrap(),
    )
    .unwrap();
    let prepared = savepoint.prepare(&[staged_primary, staged_subasset]).unwrap();
    let (primary_object_sha256, subasset_object_sha256) = {
        let mut outputs = prepared.outputs();
        (
            outputs.next().unwrap().object_sha256().clone(),
            outputs.next().unwrap().object_sha256().clone(),
        )
    };
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(
                    source_id,
                    AssetKey::project(model_path).unwrap(),
                    hash_bytes(b"model source"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test-model",
                    "1",
                    "1",
                    "acacia-editor-runtime-tests",
                    "acacia-test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![
                ManifestOutput {
                    asset_id: source_id,
                    subasset: None,
                    type_name: "acacia.asset.model".to_string(),
                    object_sha256: primary_object_sha256,
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
                ManifestOutput {
                    asset_id: subasset_id,
                    subasset: Some("node.acacia".to_string()),
                    type_name: "acacia.node.nodeasset".to_string(),
                    object_sha256: subasset_object_sha256,
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
            ],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();

    format!("{model_path}#node.acacia")
}

/// An `instance` naming an imported model's node subasset is a registry
/// reference, not a path on disk; play must enter and expand it.
#[test]
fn enter_expands_an_imported_node_subasset_instance() {
    let project = tempfile::tempdir().unwrap();
    let instance = publish_imported_node_subasset(project.path(), "Lapwing.fbx", &plain_3d_node_file("Lapwing"));

    let mut world = plain_3d_node_file("PlacedLapwing");
    world.header.name = "World".to_string();
    world.nodes[0].instance = Some(instance.into());

    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .enter(PlaySessionStart::new(&world, project.path()))
        .expect("an imported node subasset instance must expand in play");
    assert!(backend.is_active());

    let snapshot = backend.snapshot().unwrap();
    assert!(
        snapshot
            .nodes
            .iter()
            .any(|node| node.name == "PlacedLapwing".into() && node.instance.is_none()),
        "expanded instance root missing from the play world: {:?}",
        snapshot.nodes.iter().map(|node| &node.name).collect::<Vec<_>>()
    );
}
