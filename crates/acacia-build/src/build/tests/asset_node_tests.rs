
#[test]
fn import_preserves_preassigned_asset_ids() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let fixed_id = AssetId::from_uuid(uuid::Uuid::from_u128(
        0x11111111_2222_3333_4444_555555555555,
    ));

    std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
    std::fs::write(project_dir.join("assets/data/payload.txt"), b"payload").unwrap();
    std::fs::write(
        project_dir.join("assets.registry"),
        format!(
            r#"
[[assets]]
id = "{fixed_id}"
path = "assets/data/payload.txt"
type_name = "TextAsset"
"#
        ),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_import(&ctx).unwrap();

    // Step 1 keys the cache directory by platform profile: the default
    // profile name is `"desktop"`.
    assert!(ctx
        .cache_dir
        .join("desktop")
        .join(format!("{fixed_id}.bin"))
        .exists());
    let registry_source = std::fs::read_to_string(project_dir.join("assets.registry")).unwrap();
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();
    assert!(registry.lookup(fixed_id).is_some());
}

#[test]
fn cache_file_index_prefers_target_profile_over_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join(".acacia-cache");
    let id = AssetId::new();

    std::fs::create_dir_all(cache_dir.join("web")).unwrap();
    std::fs::create_dir_all(cache_dir.join("desktop")).unwrap();
    let web_path = cache_dir.join("web").join(format!("{id}.tex"));
    let desktop_path = cache_dir.join("desktop").join(format!("{id}.bin"));
    std::fs::write(&web_path, b"web").unwrap();
    std::fs::write(&desktop_path, b"desktop").unwrap();

    let index = CacheFileIndex::build(&cache_dir, "web").unwrap();
    assert_eq!(index.lookup(id).as_deref(), Some(web_path.as_path()));
}

#[test]
fn build_step_generates_project_audio_buses() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("settings/project")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("settings/project/audio_mixer.toml"),
        r#"
[[buses]]
name = "Master"
id = 0

[[buses]]
name = "Music"
id = 1
parent = "Master"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_generate_project_audio_buses(&ctx).unwrap();

    let generated =
        std::fs::read_to_string(project_dir.join("assets/scripts/ProjectAudioBuses.g.cs")).unwrap();
    assert!(generated.contains("namespace TestGame.Scripts;"));
    assert!(generated.contains("public static AudioBusId Music => new(1u);"));
}

#[test]
fn scaffold_project_registry_and_world_refs_are_valid() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("scaffold-project");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/scaffold-project");
    copy_dir_recursive(&fixture, &project_dir).unwrap();

    let registry_path = project_dir.join("assets.registry");
    let registry_source = std::fs::read_to_string(&registry_path).unwrap();
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();

    for entry in registry.all_entries() {
        let asset_path = project_dir.join("assets").join(&entry.path);
        assert!(
            asset_path.exists(),
            "missing scaffold project asset {} for {}",
            asset_path.display(),
            entry.id
        );
    }

    let worlds_dir = project_dir.join("assets/worlds");
    for world_path in walk_files(&worlds_dir).unwrap() {
        if world_path.extension().and_then(|ext| ext.to_str()) != Some("acacia") {
            continue;
        }
        let source = std::fs::read_to_string(&world_path).unwrap();
        let value = toml::from_str::<toml::Value>(&source).unwrap();
        let mut refs = Vec::new();
        collect_asset_ids_from_toml(&value, &mut refs);
        for asset_id in refs {
            assert!(
                registry.lookup(asset_id).is_some(),
                "scaffold project world {} references unregistered asset {}",
                world_path.display(),
                asset_id
            );
        }
    }
}

fn collect_asset_ids_from_toml(value: &toml::Value, out: &mut Vec<AssetId>) {
    match value {
        toml::Value::String(value) => {
            if let Ok(id) = AssetId::from_str(value) {
                out.push(id);
            }
        }
        toml::Value::Array(values) => {
            for value in values {
                collect_asset_ids_from_toml(value, out);
            }
        }
        toml::Value::Table(values) => {
            for (key, value) in values {
                // `id`/`parent` carry node-identity UUIDs, not asset refs.
                if key == "id" || key == "parent" {
                    continue;
                }
                collect_asset_ids_from_toml(value, out);
            }
        }
        _ => {}
    }
}

#[test]
fn pack_complex_tree_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    let node_asset_toml = r#"[node_file]
id = "00000000-0000-0000-0000-000000000101"
name = "enemy-grunt"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000110"
name = "EnemyGrunt"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Health]
max_hp = 100
"#;
    std::fs::write(
        project_dir.join("assets/node-assets/enemy_grunt.acacia"),
        node_asset_toml,
    )
    .unwrap();

    let tree_toml = r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "complex-tree"
format_version = 1

[node_file.settings]
ambient_color = [0.2, 0.2, 0.3]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "environment"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "player"
order = 1
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000010"

[node.transform_3d]
position = [5.0, 0.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshRenderer3D]
mesh = "assets://meshes/character.glb"
material = "assets://materials/default.material"

[node.components.Rigidbody3D]
mass = 80.0
use_gravity = true

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "enemy-instance"
order = 2
dimension = "3d"
instance = "assets/node-assets/enemy_grunt.acacia"

[node.transform_3d]
position = [10.0, 0.0, -5.0]
rotation = [0.0, 0.7071, 0.0, 0.7071]
scale = [1.0, 1.0, 1.0]

[node.overrides.components.Health]
max_hp = 50
"#;
    std::fs::write(project_dir.join("assets/worlds/complex.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_nodes(&ctx).unwrap();

    let bin_path = ctx.build_dir.join("data/worlds/complex.bin");
    assert!(bin_path.exists());

    let bin_data = std::fs::read(&bin_path).unwrap();
    let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
    assert_eq!(roundtrip.header.name, "complex-tree");
    assert_eq!(roundtrip.header.settings.ambient_color, [0.2, 0.2, 0.3]);
    assert_eq!(roundtrip.nodes.len(), 3);

    assert_eq!(roundtrip.nodes[0].name, "environment");
    assert!(roundtrip.nodes[0].parent.is_none());

    assert_eq!(roundtrip.nodes[1].name, "player");
    assert!(roundtrip.nodes[1].parent.is_some());
    assert!(roundtrip.nodes[1].components.contains_key("MeshRenderer3D"));
    assert!(roundtrip.nodes[1].components.contains_key("Rigidbody3D"));

    assert_eq!(roundtrip.nodes[2].name, "enemy-instance");
    assert!(roundtrip.nodes[2].instance.is_none());
    assert!(roundtrip.nodes[2].overrides.is_none());
    let health = roundtrip.nodes[2].components["Health"].as_table().unwrap();
    assert_eq!(health["max_hp"].as_integer(), Some(50));
}

#[test]
fn pack_2d_tree_round_trip_as_acnd() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let tree_toml = r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "two-d-tree"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "camera"
order = 0

[node.transform_2d]
position = [10.0, 20.0]
rotation = 0.25
scale = [1.0, 1.0]
"#;
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_nodes(&ctx).unwrap();

    let bin_path = ctx.build_dir.join("data/worlds/main.bin");
    let bin_data = std::fs::read(&bin_path).unwrap();
    assert_eq!(&bin_data[0..4], b"ACND");
    let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
    let transform_2d = roundtrip.nodes[0]
        .transform_2d
        .as_ref()
        .expect("2D transform should be preserved in binary");
    assert_eq!(transform_2d.position, [10.0, 20.0]);
    assert_eq!(transform_2d.rotation, 0.25);
}

#[test]
fn pack_scripted_node_requires_compiled_field_map() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "scripted-pack"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "scripted"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0

[node.scripts."Game.Player"]
Speed = 4.0
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = step_pack_nodes(&ctx).expect_err("scripted worlds need compiled metadata");
    assert!(
        error.to_string().contains("without compiled field_map.bin"),
        "unexpected error: {error}"
    );
    assert!(
        error.to_string().contains("Game.Player"),
        "error should name the offending managed script: {error}"
    );
}

#[test]
fn pack_native_only_scripted_node_without_field_map() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "native-pack"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    // A native (`<crate>::<Type>`) script with no C# csproj / field_map.bin.
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "native"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0

[node.scripts."my_game::Enemy"]
speed = 9.0
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_nodes(&ctx).expect("native-only scripted world packs without field_map.bin");

    let packed = std::fs::read(ctx.build_dir.join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read_binary(&packed).unwrap();
    let script = roundtrip.nodes[0].scripts["my_game::Enemy"]
        .as_table()
        .unwrap();
    assert_eq!(script["speed"].as_float(), Some(9.0));
}

#[test]
fn pack_mixed_managed_and_native_scripted_node_requires_field_map() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "mixed-pack"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    // One node carrying BOTH a native and a managed script: the managed entry
    // still requires the compiled field map.
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "mixed"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0

[node.scripts."my_game::Enemy"]
speed = 9.0

[node.scripts."Game.Player"]
Health = 100
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = step_pack_nodes(&ctx).expect_err("mixed managed+native worlds need compiled metadata");
    assert!(
        error.to_string().contains("without compiled field_map.bin"),
        "unexpected error: {error}"
    );
    assert!(
        error.to_string().contains("Game.Player"),
        "error should name the offending managed script: {error}"
    );
}

#[test]
fn pack_rejects_stale_field_map_version() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "stale-map"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/Game.csproj"),
        "<Project />",
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&4u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(output.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        output.join("behavior_manifest.json"),
        r#"{"schemaVersion":1,"behaviors":[]}"#,
    )
    .unwrap();

    let error = step_pack_nodes(&ctx).expect_err("v4 field maps must be rejected");
    assert!(
        error
            .to_string()
            .contains("unsupported field_map version: 4"),
        "unexpected error: {error}"
    );
}

#[test]
fn pack_preserves_zero_field_behavior_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "fieldless-script"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/Game.csproj"),
        "<Project />",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "50000000-0000-0000-0000-000000000001"
name = "fieldless"
format_version = 1

[[node]]
id = "60000000-0000-0000-0000-000000000001"
name = "root"
order = 0

[node.scripts."Game.Marker"]
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    let type_id = 8616584889046387480u64;
    let layout_fingerprint = acacia_scripting_core::field_map::seal_script_layout_fingerprint(
        acacia_scripting_core::field_map::FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        },
    )
    .unwrap()
    .layout_fingerprint;
    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&acacia_scripting_core::field_map::VERSION.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&1u16.to_le_bytes());
    field_map.extend_from_slice(&type_id.to_le_bytes());
    field_map.extend_from_slice(&layout_fingerprint.to_le_bytes());
    field_map.extend_from_slice(&0u64.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u32.to_le_bytes());
    field_map.extend_from_slice(&1u32.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&2u32.to_le_bytes());
    field_map.extend_from_slice(b"{}");
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(output.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        output.join("behavior_manifest.json"),
        r#"{"schemaVersion":1,"behaviors":[{"fullName":"Game.Marker","name":"Marker","typeId":8616584889046387480,"callbackMask":0,"dimension":"general"}]}"#,
    )
    .unwrap();

    step_pack_nodes(&ctx).unwrap();
    let packed = std::fs::read(ctx.build_dir.join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read_binary(&packed).unwrap();
    assert!(roundtrip.nodes[0].scripts.contains_key("Game.Marker"));
}

#[test]
fn pack_tree_rejects_conflicting_transform_tables() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let tree_toml = r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "bad-tree"
format_version = 1

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "bad"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = step_pack_nodes(&ctx).expect_err("conflicting transforms should fail packing");
    assert!(
        error
            .to_string()
            .contains("both [node.transform_3d] and [node.transform_2d]"),
        "unexpected error: {error}"
    );
}
