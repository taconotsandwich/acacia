use super::*;

#[test]
fn play_app_frames_complete_assets_with_loaded_dependencies() {
    use acacia_loader::{
        AssetServer, BinaryCatalog, Bytes, BytesLoader, CatalogEntry, Compression, GroupDescriptor,
        GroupId, HandleState,
    };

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
            compression: Compression::None,
            always_loaded: false,
        };
        let entries = [parent, child].map(|id| CatalogEntry {
            asset_id: id,
            type_name: "acacia.loader.bytes".into(),
            content_group: group.id,
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: if id == parent {
                vec![child]
            } else {
                Vec::new()
            },
            keys: vec![format!("project://assets/dependency-fixture/{id}.bytes")],
            labels: Vec::new(),
        });
        let (parent_handle, child_handle) = {
            let server = app.world.resource_mut::<AssetServer>();
            // Register explicitly so this checks frame processing even when
            // the app has only a bare server with no loader plugin installed.
            server.register_loader(BytesLoader);
            server.add_catalog(
                BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &[group]).unwrap())
                    .unwrap(),
            );
            let child = server.load_from_bytes::<Bytes>(child, b"child");
            let parent = server.load_from_bytes::<Bytes>(parent, b"parent");
            (parent, child)
        };
        assert_eq!(child_handle.state(), HandleState::Loaded);
        assert_eq!(parent_handle.state(), HandleState::Loading);
        app.update();
        assert_eq!(
            parent_handle.state(),
            HandleState::Loaded,
            "scripting={scripting}"
        );
        assert_eq!(parent_handle.get().unwrap().bytes, b"parent");
        app.shutdown().unwrap();
    }
}

#[test]
fn enter_loads_world_and_reports_logs() {
    let project = physics_project();
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();

    let result = backend.enter(&world, project.path()).unwrap();
    assert!(backend.is_active());
    assert_eq!(result.frame, 0);
    assert!(result.logs.iter().any(|log| log.message.contains("loaded")));

    // The freshly loaded world reads back at the authored height.
    let readback = backend.snapshot().unwrap();
    assert!((body_y(&readback) - 10.0).abs() < 1e-4);
}

#[test]
fn enter_reports_the_player_settings_target_frame_rate() {
    let world = falling_body_world(10.0);
    let unpaced = tempfile::tempdir().unwrap();
    write_test_manifest(unpaced.path(), &["acacia-physics3d"], "");
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, unpaced.path()).unwrap();
    assert_eq!(
        backend.target_frame_rate(),
        None,
        "no authored rate, no pace"
    );
    backend.exit().unwrap();

    let paced = tempfile::tempdir().unwrap();
    write_test_manifest(paced.path(), &["acacia-physics3d"], "");
    write_test_setting(
        paced.path(),
        "settings/player/player.acaciadata",
        "target_frame_rate = 30\n",
    );
    backend.enter(&world, paced.path()).unwrap();
    assert_eq!(backend.target_frame_rate(), Some(30));
    backend.exit().unwrap();
    assert_eq!(
        backend.target_frame_rate(),
        None,
        "a closed session has no pace"
    );
}

/// The bytes an import writes for `markup`. Play mounts the compiled document
/// the importer staged, so the fixture stages exactly that.
fn compiled_ui_document(markup: &str) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("assets/ui/hud.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("fixture markup must compile:\n{errors}"))
        .to_bytes()
}

#[test]
fn enter_hydrates_ui_documents_for_live_play_snapshots() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-ui"], "");
    let asset_id = AssetId::new();
    let ui_dir = project.path().join("assets/ui");
    std::fs::create_dir_all(&ui_dir).unwrap();
    let markup = "<!doctype html><html><body><div id=\"probe\">Ready</div></body></html>";
    std::fs::write(ui_dir.join("hud.html"), markup).unwrap();
    let target = acacia_asset::ImportTarget::default();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
        "schema = 1\n\n[[assets]]\nid = \"{asset_id}\"\npath = \"assets/ui/hud.html\"\nkey = \"project://assets/ui/hud.html\"\ntype_name = \"acacia.uicore.compileduidocument\"\n\n[assets.importer]\nimporter_id = \"ui-document\"\n\n[assets.importer.settings]\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{asset_id}.uidocdata"));
    std::fs::write(&staged, compiled_ui_document(markup)).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    asset_id,
                    acacia_asset::AssetKey::project("assets/ui/hud.html").unwrap(),
                    acacia_asset::hash_file(&ui_dir.join("hud.html")).unwrap(),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "ui-document",
                    "v1",
                    "v1",
                    "acacia-ui",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id,
                subasset: None,
                type_name: "acacia.uicore.compileduidocument".to_string(),
                object_sha256,
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();

    let world = ui_canvas_world(asset_id);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    backend.step(1).unwrap();

    {
        let world = &backend.session.as_ref().unwrap().app.world;
        let server = world.resource::<acacia_loader::AssetServer>();
        let imported = server
            .load_key::<acacia_ui::CompiledUiDocument>("project://assets/ui/hud.html")
            .expect("Play scripts can resolve imported assets by canonical key");
        assert_eq!(imported.id(), asset_id);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while imported.state() == acacia_loader::HandleState::Loading {
            assert!(
                std::time::Instant::now() < deadline,
                "imported document load timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            imported.get().is_some(),
            "the imported document loads through AssetServer"
        );
    }

    let snapshots = backend.ui_canvas_snapshots().unwrap();
    assert_eq!(snapshots.len(), 1);
    let mut mirrored = acacia_ui::MountedUiInstance::new(
        std::sync::Arc::new(
            acacia_ui::CompiledUiDocument::from_bytes(&compiled_ui_document(
                "<html><body></body></html>",
            ))
            .unwrap(),
        ),
        None,
    );
    acacia_ui::snapshot::restore(&mut mirrored, &snapshots[0].presentation).unwrap();
    assert!(mirrored.element_handle("probe").is_some());
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn enter_round_trips_render3d_components_in_headless_play() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering3d"], "");
    let world = render3d_authoring_world();
    let node_id = world.nodes[0].id;

    let mut backend = RuntimePlayBackend::new();
    let result = backend.enter(&world, project.path()).unwrap();

    assert!(
        !result
            .logs
            .iter()
            .any(|log| log.message.contains("Skipped component")),
        "render3d components must survive canonicalization: {:?}",
        result.logs
    );

    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert!(
        session
            .app
            .world
            .get_component::<acacia_render3d::Camera3D>(entity)
            .is_some(),
        "Camera3D must load into the headless play world"
    );
    let light = session
        .app
        .world
        .get_component::<acacia_light3d::DirectionalLight3D>(entity)
        .expect("DirectionalLight3D must load into the headless play world");
    assert_eq!(light.intensity, 2.5);
    drop(light);

    let registry = session
        .app
        .world
        .get_resource::<NodeComponentRegistry>()
        .unwrap();
    let camera_key = acacia_node::file::component_storage_key(
        registry.get_by_name("Camera3D").unwrap().descriptor.id,
    );
    let light_key = acacia_node::file::component_storage_key(
        registry
            .get_by_name("DirectionalLight3D")
            .unwrap()
            .descriptor
            .id,
    );
    drop(registry);

    let before_step = backend.snapshot().unwrap();
    backend.step(1).unwrap();
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(
        snapshot, before_step,
        "headless Render3D systems must not mutate the authored snapshot while preserving descriptors"
    );
    let components = &snapshot.nodes[0].components;
    assert!(
        components.get(camera_key.as_str()).is_some(),
        "play snapshots must write Camera3D back"
    );
    assert!(
        components.get(light_key.as_str()).is_some(),
        "play snapshots must write DirectionalLight3D back"
    );
}

/// A project made from the default template plays: its world carries every
/// field its components require.
#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn a_new_default_template_project_enters_headless_play() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("default-template");
    acacia_project::scaffold::create_project(
        &project,
        "default-template",
        acacia_project::scaffold::ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    let source = std::fs::read_to_string(project.join("assets/worlds/main.acacia")).unwrap();
    let world = acacia_node::parse_node_file(&source).unwrap();

    RuntimePlayBackend::new().enter(&world, &project).unwrap();
}

#[test]
fn enter_loads_multi_root_world() {
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new();

    let result = backend.enter(&world, Path::new(".")).unwrap();

    assert_eq!(result.frame, 0);
    assert!(
        result
            .logs
            .iter()
            .any(|log| log.message.contains("loaded 2 entities"))
    );
    let readback = backend.snapshot().unwrap();
    assert_eq!(
        readback
            .nodes
            .iter()
            .filter(|node| node.parent.is_none())
            .count(),
        2
    );
}

#[test]
fn enter_hydrates_authored_classification_settings_at_play_start() {
    use acacia_ecs::layers::{PhysicsLayerNames, RenderLayerNames};
    let project = physics_project();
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
    std::fs::write(
        settings_dir.join("tags.acaciadata"),
        "tags = [\"Enemy.Boss\"]\n",
    )
    .unwrap();
    let mut world = falling_body_world(10.0);
    let tagged_id = world.nodes[0].id;
    let tag_key = acacia_api_desc::DescriptorKey::new("acacia.core.Tags").unwrap();
    world.nodes[0]
        .components
        .remove(&tag_key.descriptor_id().to_string());
    let tags: acacia_binary::Table = toml::from_str("names = [\"Enemy.Boss\"]").unwrap();
    world.nodes[0]
        .components
        .insert("Tags".into(), acacia_binary::Value::Table(tags));
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    let world = &backend.session.as_ref().unwrap().app.world;
    let tag = world
        .resource::<acacia_ecs::TagRegistry>()
        .resolve("Enemy.Boss")
        .unwrap();
    let entity = world.lookup_by_id(tagged_id).unwrap();
    assert!(
        world
            .get_component::<acacia_ecs::Tags>(entity)
            .unwrap()
            .has_tag(tag)
    );
    assert_eq!(
        world.resource::<RenderLayerNames>().get(1),
        Some("Gameplay")
    );
    assert_eq!(world.resource::<RenderLayerNames>().get(3), Some("UI"));
    assert_eq!(world.resource::<PhysicsLayerNames>().get(1), Some("Enemy"));
    assert_eq!(
        world.resource::<acacia_app::CollisionSettings>().presets["Player"],
        acacia_ecs::CollisionFilter {
            membership: 1,
            mask: 2
        }
    );
}

#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn scripting_play_app_loads_authored_input_settings() {
    let project = tempfile::tempdir().unwrap();
    let settings_dir = project.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("input.acaciadata"),
        r#"
type = "InputSettings"
log_capacity = 120

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    acacia_app::load_all_authored_settings(&mut app.world, project.path());
    {
        let input = app.world.resource_mut::<InputResource>();
        assert!(input.action_maps.maps.is_empty());
        let asset=acacia_input::config::InputConfig::from_asset_toml(r#"
type = "InputActionMapAsset"
[maps.Player.actions.Move]
type = "Vector2"

[[maps.Player.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/ArrowUp", down = "Keyboard/ArrowDown", left = "Keyboard/ArrowLeft", right = "Keyboard/ArrowRight" }

[maps.Player.actions.Click]
type = "Button"

[[maps.Player.actions.Click.bindings]]
scheme = "KeyboardMouse"
path = "Mouse/LeftButton"
"#).unwrap();
        let prepared = input.prepare_asset_maps("player", &asset).unwrap();
        input.apply_prepared_asset_maps(prepared);
    }

    let input = app.world.resource::<InputResource>();
    assert_eq!(
        input
            .action_maps
            .schemes
            .iter()
            .find(|scheme| scheme.default)
            .map(|scheme| scheme.name.as_str()),
        Some("KeyboardMouse")
    );
    let player = input
        .action_maps
        .maps
        .get("Player")
        .expect("Player action map loaded");
    assert!(
        player.actions.contains_key("Move"),
        "Player/Move action loaded"
    );
    assert!(
        player.actions.contains_key("Click"),
        "Player/Click action loaded"
    );
}

#[test]
fn enter_without_settings_dir_keeps_default_layers() {
    use acacia_ecs::layers::RenderLayerNames;

    // No settings/project/ at all: play still starts and the world keeps the
    // default layer names (the hydration call is a no-op for a missing dir).
    let project = physics_project();
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();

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
            format_version: 1,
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
        AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord,
        ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
        ManifestOutput, ProjectImportStore, hash_bytes,
    };

    let source_id = acacia_core::AssetId::new();
    let subasset_id = acacia_core::AssetId::subasset(source_id, "node.acacia");
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = 1\n\n[[assets]]\nid = \"{source_id}\"\npath = \"{model_path}\"\nkey = \"project://{model_path}\"\ntype_name = \"acacia.asset.model\"\n\n[assets.importer]\nimporter_id = \"test-model\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"{model_path}#node.acacia\"\nkey = \"project://{model_path}#node.acacia\"\ntype_name = \"acacia.node.nodeasset\"\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged_primary = savepoint.output_dir().join(format!("{source_id}.bin"));
    std::fs::write(&staged_primary, b"model payload").unwrap();
    let staged_subasset = savepoint.output_dir().join(format!("{subasset_id}.bin"));
    std::fs::write(
        &staged_subasset,
        acacia_node::binary::write_binary(source).unwrap(),
    )
    .unwrap();
    let prepared = savepoint
        .prepare(&[staged_primary, staged_subasset])
        .unwrap();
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
                },
                ManifestOutput {
                    asset_id: subasset_id,
                    subasset: Some("node.acacia".to_string()),
                    type_name: "acacia.node.nodeasset".to_string(),
                    object_sha256: subasset_object_sha256,
                    dependencies: Vec::new(),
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
    let instance = publish_imported_node_subasset(
        project.path(),
        "Lapwing.fbx",
        &plain_3d_node_file("Lapwing"),
    );

    let mut world = plain_3d_node_file("PlacedLapwing");
    world.header.name = "World".to_string();
    world.nodes[0].instance = Some(instance.into());

    let mut backend = RuntimePlayBackend::new();
    backend
        .enter(&world, project.path())
        .expect("an imported node subasset instance must expand in play");
    assert!(backend.is_active());

    let snapshot = backend.snapshot().unwrap();
    assert!(
        snapshot
            .nodes
            .iter()
            .any(|node| node.name == "PlacedLapwing".into() && node.instance.is_none()),
        "expanded instance root missing from the play world: {:?}",
        snapshot
            .nodes
            .iter()
            .map(|node| &node.name)
            .collect::<Vec<_>>()
    );
}
