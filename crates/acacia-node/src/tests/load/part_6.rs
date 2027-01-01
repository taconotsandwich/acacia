#[cfg(feature = "dimension-3d")]
#[test]
fn non_unit_rotation_is_normalized_on_load() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Normalize Rotation Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "ScaledRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 2.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str).unwrap();
    let entity = result.all_entities[0];
    let transform = world.get_component::<Transform3D>(entity).unwrap();

    assert!((transform.local_rotation().length() - 1.0).abs() < 1e-6);
    assert!(transform.local_rotation().to_glam().abs_diff_eq(Quat::IDENTITY, 1e-6));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn instantiate_node_asset_rejects_invalid_root_transform_override() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Root Override Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = setup_world();
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml_str,
        Some(NodeRootPlacement::D3(
            Transform3D::identity().with_local_position(Vector3::new(f32::INFINITY, 0.0, 0.0)),
        )),
    );

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Transform3D" && message.contains("root_transform.position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn instantiate_node_asset_rejects_duplicate_source_uuids_without_spawning() {
    let registry = setup_registry();
    let duplicate_id = "00000000-0000-0000-0000-000000000010";
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Duplicate NodeAsset Node Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = setup_world();
    let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

    assert!(matches!(
        result,
        Err(NodeError::DuplicateUuid(id)) if id.to_string() == duplicate_id
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn instantiate_node_asset_rejects_multiple_roots_without_spawning() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Multi Root NodeAsset Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000011"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = setup_world();
    let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

    assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn unknown_component_errors() {
    let registry = setup_registry();
    let unknown_id = "99999999-0000-0000-0000-000000000001";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Unknown Component Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{unknown_id}"]

[node.components."{unknown_id}".fields]
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);

    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == unknown_id
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn invalid_node_name_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Name Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "bad/name"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Name" && message.contains("reserved character")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn malformed_descriptor_envelope_errors() {
    let registry = setup_registry();
    let descriptor_id = registry
        .get_by_name("Speed")
        .expect("Speed descriptor registered")
        .component_descriptor
        .id;
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Descriptor Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{descriptor_id}"]
fields = 1
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, .. }) if component == descriptor_id.to_string()
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn short_component_alias_is_rejected() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Speed>(
        "ParticleSystem2D",
        vec![acacia_api_desc::field_descriptor!("value", "Value", FieldType::F32)],
    );

    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Speed>("Speed");

    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Short Alias Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.ParticleSystem]
value = 3.5
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == "ParticleSystem"
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_attaches_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Fields Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
Target = [10.0, 0.0, 0.0]
Waypoints = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]
Tags = ["patrol", "melee"]
Ranges = []
"#
    );

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("entity must have PendingScriptFields");

    assert!(pending.scripts.contains_key("EnemyAI"));
    let parsed = acacia_binary::binary_value::decode_table(&pending.scripts["EnemyAI"]).unwrap();
    assert_eq!(parsed["Speed"], acacia_binary::Value::Float(5.0));

    // Authored arrays survive the staging encode as arrays, and read back as the
    // list fields a script declares - including an empty one, which stays a value
    // rather than collapsing to "unauthored".
    let fields = acacia_script_fields::AuthoredScriptFields::parse(&pending.scripts["EnemyAI"]).unwrap();
    assert_eq!(
        fields.read_list::<acacia_core::Vector3>("Waypoints"),
        Ok(Some(vec![
            acacia_core::Vector3::UNIT_X,
            acacia_core::Vector3::UNIT_X * 2.0,
        ]))
    );
    assert_eq!(
        fields.read_list::<String>("Tags"),
        Ok(Some(vec!["patrol".to_owned(), "melee".to_owned()]))
    );
    assert_eq!(fields.read_list::<f32>("Ranges"), Ok(Some(Vec::new())));
    assert_eq!(fields.read_list::<f32>("Absent"), Ok(None));
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_stages_disabled_pending_script_fields_without_losing_attachment_state() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Disabled Script Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnabledAI]
Speed = 5.0

[node.scripts.DisabledAI]
Speed = 7.0

[node.scripts.DisabledAI.__acacia]
enabled = false
"#
    );

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("script tables should create PendingScriptFields");

    assert!(pending.scripts.contains_key("EnabledAI"));
    assert!(pending.scripts.contains_key("DisabledAI"));
    assert_eq!(pending.is_enabled("EnabledAI"), Some(true));
    assert_eq!(pending.is_enabled("DisabledAI"), Some(false));
    let parsed = acacia_binary::binary_value::decode_table(&pending.scripts["EnabledAI"]).unwrap();
    assert!(!parsed.contains_key(crate::file::COMPONENT_METADATA_TABLE));
    let parsed = acacia_binary::binary_value::decode_table(&pending.scripts["DisabledAI"]).unwrap();
    assert_eq!(parsed["Speed"], acacia_binary::Value::Float(7.0));
    assert!(!parsed.contains_key(crate::file::COMPONENT_METADATA_TABLE));
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_no_scripts_no_pending_component() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "No Scripts"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Plain"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    assert!(
        world.get_component::<PendingScriptFields>(entity).is_none(),
        "entity without scripts must not have PendingScriptFields"
    );
}

#[cfg(all(feature = "managed-scripting", feature = "dimension-3d"))]
#[test]
fn save_preserves_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#
    );

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    // Save back and verify scripts table is preserved.
    let tree = save_node(
        &world,
        &registry,
        result.node_id,
        &result.node_name,
        &result.all_entities,
    )
    .unwrap();

    assert!(!tree.nodes[0].scripts.is_empty(), "scripts table must be preserved");
    assert!(tree.nodes[0].scripts.contains_key("EnemyAI"));

    let enemy = &tree.nodes[0].scripts["EnemyAI"];
    if let acacia_binary::Value::Table(t) = enemy {
        assert_eq!(t["Speed"], acacia_binary::Value::Float(5.0));
    } else {
        panic!("scripts.EnemyAI must be a table");
    }
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
fn scripted_node_toml(script: &str) -> String {
    format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Missing Script Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts."{script}"]
Speed = 5.0
"#
    )
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
fn world_with_reference_registry(owned: &[&str]) -> World {
    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let mut reference_fields = acacia_script_fields::ScriptReferenceFieldRegistry::new();
    for script in owned {
        reference_fields.register_script(*script, Vec::new()).unwrap();
    }
    world.insert_resource(reference_fields);
    world
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
fn staged_speed(world: &World, entity: acacia_core::Entity, script: &str) -> acacia_binary::Value {
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("authored script fields must survive load");
    let blob = pending
        .scripts
        .get(script)
        .expect("authored script name must survive load");
    acacia_binary::binary_value::decode_table(blob).unwrap()["Speed"].clone()
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_warns_for_managed_script_absent_from_the_reference_registry() {
    let registry = setup_registry();
    let mut world = world_with_reference_registry(&["Game.PresentAI"]);

    let result = load_node(&mut world, &registry, &scripted_node_toml("Game.MissingAI")).unwrap();

    assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
    let warning = &result.warnings[0];
    assert!(warning.contains("Game.MissingAI"), "{warning}");
    assert!(warning.contains("Enemy"), "{warning}");
    assert!(warning.contains("00000000-0000-0000-0000-000000000010"), "{warning}");

    // The authored data is preserved so routing succeeds once the script is back.
    let entity = result.all_entities[0];
    assert_eq!(
        staged_speed(&world, entity, "Game.MissingAI"),
        acacia_binary::Value::Float(5.0)
    );
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_does_not_warn_for_managed_script_present_in_the_reference_registry() {
    let registry = setup_registry();
    let mut world = world_with_reference_registry(&["Game.PresentAI"]);

    let result = load_node(&mut world, &registry, &scripted_node_toml("Game.PresentAI")).unwrap();

    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let entity = result.all_entities[0];
    assert_eq!(
        staged_speed(&world, entity, "Game.PresentAI"),
        acacia_binary::Value::Float(5.0)
    );
}

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_leaves_unowned_native_script_names_to_the_runtime_router() {
    let registry = setup_registry();
    let mut world = world_with_reference_registry(&["Game.PresentAI"]);

    let result = load_node(&mut world, &registry, &scripted_node_toml("game::Enemy")).unwrap();

    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let entity = result.all_entities[0];
    assert_eq!(
        staged_speed(&world, entity, "game::Enemy"),
        acacia_binary::Value::Float(5.0)
    );
}
