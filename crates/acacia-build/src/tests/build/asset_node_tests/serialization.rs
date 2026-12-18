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

    let tree_toml = &*format!(
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "two-d-tree"
format_version = {NODE_FORMAT}

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "camera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [10.0, 20.0]
rotation = 0.25
scale = [1.0, 1.0]
"#
    );
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_pack_nodes(&ctx).unwrap();

    let bin_path = ctx.paths.product_dir().join("data/worlds/main.bin");
    let bin_data = std::fs::read(&bin_path).unwrap();
    assert_eq!(&bin_data[0..4], b"ACND");
    let roundtrip = acacia_node::binary::read::read_binary(&bin_data).unwrap();
    let transform_2d = roundtrip.nodes[0]
        .transform_2d
        .as_ref()
        .expect("2D transform should be preserved in binary");
    assert_eq!(transform_2d.position, [10.0, 20.0]);
    assert_eq!(transform_2d.rotation, 0.25);
}

#[test]
fn pack_scripted_node_requires_selected_host_metadata() {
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
        format!(
            r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "scripted"
format_version = {NODE_FORMAT}

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0
dimension = "general"

[node.scripts."Game.Player"]
Speed = 4.0
"#
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_pack_nodes(&ctx).expect_err("scripted worlds need selected host metadata");
    assert!(
        matches!(
            error,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::ResolveScriptFields {
                        source: acacia_node::NodeError::UnclaimedScriptFields { script, .. },
                        ..
                    } if script == "Game.Player"
                )
        ),
        "unexpected error: {error:?}"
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
        format!(
            r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "native"
format_version = {NODE_FORMAT}

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0
dimension = "general"

[node.scripts."my_game::Enemy"]
speed = 9.0
"#
        ),
    )
    .unwrap();

    let mut ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.script_reference_fields
        .register_script("my_game::Enemy", Vec::new())
        .unwrap();
    step_pack_nodes(&ctx).expect("selected native script metadata owns the authored fields");

    let packed = std::fs::read(ctx.paths.product_dir().join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read::read_binary(&packed).unwrap();
    let script = roundtrip.nodes[0].scripts["my_game::Enemy"].as_table().unwrap();
    assert_eq!(script["speed"].as_float(), Some(9.0));
}

#[test]
fn pack_nested_native_instance_remaps_node_refs_and_preserves_asset_refs() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "nested-native-reference-pack"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let leaf_child = uuid::Uuid::parse_str("71000000-0000-0000-0000-000000000002").unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/leaf.acacia"),
        format!(
            r#"[node_file]
id = "71000000-0000-0000-0000-000000000000"
name = "leaf"
format_version = {NODE_FORMAT}

[[node]]
id = "71000000-0000-0000-0000-000000000001"
name = "LeafRoot"
order = 0
dimension = "general"

[node.scripts."my_game::Follower"]
target = "71000000-0000-0000-0000-000000000002"
asset = "asset://sprites/hero"

[[node]]
id = "71000000-0000-0000-0000-000000000002"
name = "LeafChild"
order = 0
parent = "71000000-0000-0000-0000-000000000001"
dimension = "general"
"#
        ),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/middle.acacia"),
        format!(
            r#"[node_file]
id = "72000000-0000-0000-0000-000000000000"
name = "middle"
format_version = {NODE_FORMAT}

[[node]]
id = "72000000-0000-0000-0000-000000000001"
name = "NestedLeaf"
order = 0
dimension = "general"
instance = "assets/node-assets/leaf.acacia"
"#
        ),
    )
    .unwrap();
    let world_instance = uuid::Uuid::parse_str("73000000-0000-0000-0000-000000000001").unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "73000000-0000-0000-0000-000000000000"
name = "world"
format_version = {NODE_FORMAT}

[[node]]
id = "73000000-0000-0000-0000-000000000001"
name = "PlacedMiddle"
order = 0
dimension = "general"
instance = "assets/node-assets/middle.acacia"
"#
        ),
    )
    .unwrap();

    let mut ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.script_reference_fields
        .register_script(
            "my_game::Follower",
            vec![acacia_script_fields::ScriptReferenceField::direct("target")],
        )
        .unwrap();

    step_pack_nodes(&ctx).unwrap();

    let packed = std::fs::read(ctx.paths.product_dir().join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read::read_binary(&packed).unwrap();
    let root = roundtrip.nodes.iter().find(|node| node.id == world_instance).unwrap();
    let fields = root.scripts["my_game::Follower"].as_table().unwrap();
    assert_eq!(
        fields["target"].as_str(),
        Some(
            acacia_node::remap_descendant_id(world_instance, leaf_child)
                .to_string()
                .as_str()
        )
    );
    assert_eq!(fields["asset"].as_str(), Some("asset://sprites/hero"));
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
        format!(
            r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "mixed"
format_version = {NODE_FORMAT}

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0
dimension = "general"

[node.scripts."my_game::Enemy"]
speed = 9.0

[node.scripts."Game.Player"]
Health = 100
"#
        ),
    )
    .unwrap();

    let mut ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.script_reference_fields
        .register_script("my_game::Enemy", Vec::new())
        .unwrap();
    let error = step_pack_nodes(&ctx).expect_err("every mixed-language script needs selected metadata");
    assert!(
        matches!(
            error,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::ResolveScriptFields {
                        source: acacia_node::NodeError::UnclaimedScriptFields { script, .. },
                        ..
                    } if script == "Game.Player"
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn pack_rejects_unsupported_field_map_version() {
    const UNSUPPORTED_VERSION: u16 = acacia_script_fields::field_map::FIELD_MAP_VERSION + 1;
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp")).unwrap();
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
    std::fs::write(project_dir.join("assets/scripts/csharp/Game.csproj"), "<Project />").unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let output = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(output.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        output.join("behavior_manifest.json"),
        serde_json::json!({
            "schemaVersion": acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA,
            "behaviors": [],
        })
        .to_string(),
    )
    .unwrap();

    let error = step_pack_nodes(&ctx).expect_err("unsupported field maps must be rejected");
    assert!(
        matches!(
            error,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::InvalidCompiledScriptMetadata(io_err)
                        if io_err.kind() == std::io::ErrorKind::InvalidData
                            && io_err
                                .to_string()
                                .contains(&format!("unsupported field_map version: {UNSUPPORTED_VERSION}"))
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn pack_preserves_zero_field_behavior_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp")).unwrap();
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
    std::fs::write(project_dir.join("assets/scripts/csharp/Game.csproj"), "<Project />").unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "50000000-0000-0000-0000-000000000001"
name = "fieldless"
format_version = {NODE_FORMAT}

[[node]]
id = "60000000-0000-0000-0000-000000000001"
name = "root"
order = 0
dimension = "general"

[node.scripts."Game.Marker"]
"#
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let output = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    let type_id = 8616584889046387480u64;
    let field_entry = acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(
        acacia_script_fields::field_map::FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        },
    )
    .unwrap();
    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&acacia_script_fields::field_map::FIELD_MAP_VERSION.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&1u16.to_le_bytes());
    field_map.extend_from_slice(&field_entry.type_id.to_le_bytes());
    field_map.extend_from_slice(&field_entry.layout_fingerprint.to_le_bytes());
    field_map.extend_from_slice(&field_entry.network_schema_id.to_le_bytes());
    field_map.extend_from_slice(&field_entry.blob_size.to_le_bytes());
    field_map.extend_from_slice(&field_entry.blob_alignment.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&2u32.to_le_bytes());
    field_map.extend_from_slice(b"{}");
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(output.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        output.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":{schema},"behaviors":[{{"fullName":"Game.Marker","name":"Marker","typeId":{type_id},
                 "callbackMask":0,"dimension":"general"}}]}}"#,
            schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
        ),
    )
    .unwrap();

    step_pack_nodes(&ctx).unwrap();
    let packed = std::fs::read(ctx.paths.product_dir().join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read::read_binary(&packed).unwrap();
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

    let tree_toml = &*format!(
        r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "bad-tree"
format_version = {NODE_FORMAT}

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "bad"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    );
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_pack_nodes(&ctx).expect_err("conflicting transforms should fail packing");
    assert!(
        matches!(
            error,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::ParseNodeFile {
                        source: acacia_node::NodeError::ConflictingTransforms(_),
                        ..
                    }
                )
        ),
        "unexpected error: {error:?}"
    );
}
