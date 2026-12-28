#[test]
fn save_project_world_persists_node_edits() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let root_id = state.snapshot().nodes[0].id.clone();
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    save_project_world_from_state(&mut state).unwrap();

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir, None).unwrap();

    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn save_project_world_rejects_missing_roots() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    state.set_nodes(vec![]);
    let result = save_project_world_from_state(&mut state);

    assert!(matches!(
        result,
        Err(EditorProjectError::State(
            EditorStateError::InvalidRootCount(0)
        ))
    ));
}

#[test]
fn save_project_world_rejects_escaped_world_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "Escaped World".to_string(),
        format_version: acacia_node::NODE_FILE_FORMAT,
        settings: NodeSettings::default(),
    };
    state.set_world_document("../outside.acacia", &header);
    let result = save_project_world_from_state(&mut state);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
    assert!(!temp.path().join("outside.acacia").exists());
}

#[cfg(unix)]
#[test]
fn save_project_world_rejects_symlink_world_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let outside_world = temp.path().join("outside.acacia");
    std::fs::write(&outside_world, "outside").unwrap();
    std::os::unix::fs::symlink(
        &outside_world,
        project_dir.join("assets/worlds/outside-link.acacia"),
    )
    .unwrap();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "Escaped World".to_string(),
        format_version: acacia_node::NODE_FILE_FORMAT,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/outside-link.acacia", &header);
    let result = save_project_world_from_state(&mut state);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
    assert_eq!(std::fs::read_to_string(outside_world).unwrap(), "outside");
}

#[test]
fn register_refresh_and_delete_project_asset_update_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    let registered = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .cloned()
        .unwrap();

    let mut reopened = EditorState::default();
    let (_, reopened_service) = open_project_into_state(&mut reopened, &project_dir, None).unwrap();
    assert!(
        reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.node_asset")
    );

    delete_project_asset_journaled(&reopened_service, &mut reopened, &registered.id).unwrap();
    refresh_project_assets(&reopened_service, &mut reopened).unwrap();

    assert!(
        !reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.node_asset")
    );
}

#[test]
fn refresh_project_assets_registers_node_sources_with_canonical_type() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/card.acacia"),
        format!(
            "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Card\"\nformat_version = {}\n",
            acacia_node::NODE_FILE_FORMAT
        ),
    )
    .unwrap();

    refresh_project_assets(&service, &mut state).unwrap();

    let registry = read_test_registry(&project_dir);
    let entry = registry
        .lookup_by_path("assets/node-assets/card.acacia")
        .expect("Node asset is registered");
    assert_eq!(entry.type_name(), "acacia.node.nodeasset");
    let asset = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/node-assets/card.acacia")
        .cloned()
        .expect("Node asset appears in the browser");
    assert_eq!(asset.kind, "acacia.node.nodeasset");
}

#[test]
fn refresh_project_assets_skips_generated_and_hidden_source_dirs() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(
        &mut state,
        &project_dir,
        Some("sample-2d-minimal".to_string()),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp/obj")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp/bin")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp/.cache")).unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/csharp/Visible.cs"),
        "class Visible {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/csharp/obj/Generated.cs"),
        "class Generated {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/csharp/bin/Built.cs"),
        "class Built {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/csharp/.cache/Hidden.cs"),
        "class Hidden {}",
    )
    .unwrap();

    refresh_project_assets(&service, &mut state).unwrap();

    let asset_paths = state
        .snapshot()
        .assets
        .iter()
        .map(|asset| asset.path.clone())
        .collect::<Vec<_>>();
    assert!(
        asset_paths
            .iter()
            .any(|i: &String| i == "assets/scripts/csharp/Visible.cs")
    );
    assert!(
        !asset_paths
            .iter()
            .any(|i: &String| i == "assets/scripts/csharp/obj/Generated.cs")
    );
    assert!(
        !asset_paths
            .iter()
            .any(|i: &String| i == "assets/scripts/csharp/bin/Built.cs")
    );
    assert!(
        !asset_paths
            .iter()
            .any(|i: &String| i == "assets/scripts/csharp/.cache/Hidden.cs")
    );
}

#[test]
fn refresh_project_assets_never_reads_a_script_crate() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("script-crate-project");
    let script_crate = project_dir.join("assets/scripts/rust");
    std::fs::create_dir_all(script_crate.join("tests/editor")).unwrap();
    std::fs::create_dir_all(script_crate.join("target/debug")).unwrap();
    std::fs::write(
        acacia_project::manifest::find_project_manifest(std::path::Path::new(&project_dir)).unwrap(),
        "[engine.packages]\nenabled = []\n\n[native_plugins]\n\
         game = { path = \"assets/scripts/rust\", importers = false }\n",
    )
    .unwrap();
    // A direct-authored file and an importable one beside the crate are
    // assets; the same file types inside it or its build output are not.
    std::fs::write(
        project_dir.join("assets/scripts/Visible.cs"),
        "class Visible {}",
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/scripts/notes.txt"), "notes").unwrap();
    std::fs::write(
        script_crate.join("tests/editor/drawer.cs"),
        "class Drawer {}",
    )
    .unwrap();
    std::fs::write(script_crate.join("tests/editor/fixture.txt"), "embedded").unwrap();
    std::fs::write(script_crate.join("target/debug/Built.cs"), "class Built {}").unwrap();
    std::fs::write(script_crate.join("target/debug/output.txt"), "built").unwrap();

    let mut state = EditorState::default();
    let (_, service) = open_project_into_state(&mut state, &project_dir, None).unwrap();
    // A scan that descends into an unreadable crate directory fails.
    #[cfg(unix)]
    let set_crate_mode = |mode| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script_crate, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    #[cfg(unix)]
    set_crate_mode(0o000);
    let refreshed = refresh_project_assets(&service, &mut state);
    #[cfg(unix)]
    set_crate_mode(0o755);
    refreshed.expect("the scan must not read the script crate directory");

    let asset_paths = state
        .snapshot()
        .assets
        .iter()
        .map(|asset| asset.path.clone())
        .collect::<Vec<_>>();
    assert!(
        asset_paths
            .iter()
            .any(|i: &String| i == "assets/scripts/Visible.cs")
    );
    assert!(
        asset_paths
            .iter()
            .any(|i: &String| i == "assets/scripts/notes.txt")
    );
    assert!(
        !asset_paths
            .iter()
            .any(|path| path.starts_with("assets/scripts/rust/")),
        "{asset_paths:?}"
    );
    assert!(
        !read_test_registry(&project_dir)
            .all_entries()
            .iter()
            .any(|entry| entry.path().starts_with("assets/scripts/rust/"))
    );
}

/// Registering a file by hand follows the scan: a file inside a native script
/// crate belongs to the crate and is refused, whatever its type, while a file
/// in a sibling folder whose name merely starts the same is an asset.
#[test]
fn register_project_asset_refuses_a_file_inside_a_script_crate() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("script-crate-project");
    let script_crate = project_dir.join("assets/scripts/rust");
    std::fs::create_dir_all(script_crate.join("src")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/rustic")).unwrap();
    std::fs::write(
        acacia_project::manifest::find_project_manifest(std::path::Path::new(&project_dir)).unwrap(),
        "[engine.packages]\nenabled = []\n\n[native_plugins]\n\
         game = { path = \"assets/scripts/rust\", importers = false }\n",
    )
    .unwrap();
    let mut state = EditorState::default();
    let (_, service) = open_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::write(script_crate.join("src/fixture.txt"), "embedded").unwrap();
    std::fs::write(script_crate.join("src/Drawer.cs"), "class Drawer {}").unwrap();
    std::fs::write(project_dir.join("assets/scripts/rustic/notes.txt"), "notes").unwrap();

    for path in [
        "assets/scripts/rust/src/fixture.txt",
        "assets/scripts/rust/src/Drawer.cs",
    ] {
        assert!(matches!(
            register_project_asset(&service, &mut state, path),
            Err(EditorProjectError::SourceInScriptCrate(refused)) if refused == path
        ));
    }
    assert!(
        !read_test_registry(&project_dir)
            .all_entries()
            .iter()
            .any(|entry| entry.path().starts_with("assets/scripts/rust/"))
    );
    register_project_asset(&service, &mut state, "assets/scripts/rustic/notes.txt").unwrap();
    assert!(
        read_test_registry(&project_dir)
            .all_entries()
            .iter()
            .any(|entry| entry.path() == "assets/scripts/rustic/notes.txt")
    );
}

#[test]
fn register_project_asset_rejects_outside_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = register_project_asset(&service, &mut state, "../outside.asset");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn register_project_asset_rejects_registry_unreadable_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(matches!(
        register_project_asset(&service, &mut state, "assets/.."),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
    assert!(matches!(
        register_project_asset(&service, &mut state, "bad\u{7}path.asset"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir, None).unwrap();
}

#[test]
fn register_project_asset_normalizes_dot_prefixes_without_escape() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&service, &mut state, ".//assets/foo.png").unwrap();
    register_project_asset(&service, &mut state, ".///assets/bar.png").unwrap();
    let snapshot = state.snapshot();

    assert!(
        snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/foo.png")
    );
    assert!(
        snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/bar.png")
    );
    assert!(
        !snapshot
            .assets
            .iter()
            .any(|asset| asset.path.starts_with('/'))
    );
}

#[test]
fn register_project_asset_rejects_absolute_like_prefixes() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(matches!(
        register_project_asset(&service, &mut state, "/tmp/foo.png"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
    assert!(matches!(
        register_project_asset(&service, &mut state, "C:/foo.png"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn delete_selected_project_asset_clears_stale_selection_status() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    state.select_asset(&asset_id);
    delete_project_asset_journaled(&service, &mut state, &asset_id).unwrap();
    let snapshot = state.snapshot();

    assert!(snapshot.selected_asset_id.is_empty());
    assert_eq!(snapshot.viewport_status, "Asset selection cleared.");
}

#[test]
fn get_project_asset_by_path_uses_normalized_registry_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&service, &mut state, ".//assets/custom/player.node_asset").unwrap();
    let asset = get_project_asset_by_path(&service, &state, "assets/custom/player.node_asset")
        .unwrap()
        .unwrap();

    assert_eq!(asset.path, "assets/custom/player.node_asset");
    assert_eq!(asset.name, "player.node_asset");
}

#[test]
fn project_assets_report_import_lifecycle_state() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::write(&asset_path, "node_asset-v1").unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.txt").unwrap();

    let registered = get_project_asset_by_path(&service, &state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(registered.lifecycle_state, AssetLifecycleState::Registered);
    assert!(registered.inspector_fields.iter().any(|field| {
        field.group == "Import" && field.name == "State" && field.value == "Registered"
    }));

    let asset_id = registered.id.parse().unwrap();
    let target = acacia_asset::ImportTarget::default();
    let action = import_action_for_source(&service, &asset_path, asset_id);
    let store = publish_test_import_record(
        &project_dir,
        &target,
        ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: None,
                type_name: "acacia.loader.text".to_string(),
                object_sha256: acacia_asset::hash_bytes(b"unprepared-test-output"),
                dependencies: Vec::new(),
            }],
        },
        &[("player.asset", b"node_asset-v1")],
    );
    let object_path = store
        .output_path(&target, asset_id)
        .unwrap()
        .expect("published output");

    refresh_project_assets(&service, &mut state).unwrap();
    let imported = get_project_asset_by_path(&service, &state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(imported.lifecycle_state, AssetLifecycleState::Imported);

    std::fs::write(&object_path, "tampered-cache").unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let tampered = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .cloned()
        .unwrap();
    assert_eq!(tampered.lifecycle_state, AssetLifecycleState::ImportStale);
    std::fs::write(&object_path, "node_asset-v1").unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let repaired = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .cloned()
        .unwrap();
    assert_eq!(repaired.lifecycle_state, AssetLifecycleState::Imported);

    std::fs::write(&asset_path, "node_asset-changed").unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let stale = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .clone();
    assert_eq!(stale.lifecycle_state, AssetLifecycleState::ImportStale);

    let mut reopened = EditorState::default();
    let (_, reopened_service) = open_project_into_state(&mut reopened, &project_dir, None).unwrap();
    let refreshed_on_open =
        get_project_asset_by_path(&reopened_service, &reopened, "assets/custom/player.txt")
            .unwrap()
            .unwrap();
    assert_eq!(
        refreshed_on_open.lifecycle_state,
        AssetLifecycleState::Imported
    );

    std::fs::remove_file(asset_path).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let missing = get_project_asset_by_path(&service, &state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(missing.lifecycle_state, AssetLifecycleState::SourceMissing);
}

#[test]
fn register_project_asset_reads_acaciadata_type_header_immediately() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
    std::fs::write(
        project_dir.join("assets/data/enemy.acaciadata"),
        "type = \"game.enemy\"\nlives = 3\n",
    )
    .unwrap();

    register_project_asset(&service, &mut state, "assets/data/enemy.acaciadata").unwrap();

    let registry = acacia_asset::ProjectImportStore::open(&project_dir)
        .unwrap()
        .registry()
        .clone();
    assert_eq!(
        registry
            .lookup_by_path("assets/data/enemy.acaciadata")
            .unwrap()
            .type_name(),
        "game.enemy"
    );
    let entry = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/data/enemy.acaciadata")
        .unwrap()
        .clone();
    assert_eq!(entry.kind, "game.enemy");
    assert_eq!(entry.data_type_name.as_deref(), Some("game.enemy"));

    std::fs::write(project_dir.join("assets/data/untyped.acaciadata"), "lives = 3\n").unwrap();
    let error = register_project_asset(&service, &mut state, "assets/data/untyped.acaciadata").unwrap_err();
    assert!(
        matches!(
            &error,
            EditorProjectError::InvalidDataAssetTypeHeader(path) if path == "assets/data/untyped.acaciadata"
        ),
        "{error}"
    );
}
