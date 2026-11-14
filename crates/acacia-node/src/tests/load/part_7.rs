#[cfg(all(not(feature = "scripting"), feature = "dimension-3d"))]
#[test]
fn scripting_off_rejects_script_tables_before_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#;

    let mut world = setup_world();
    let error = load_node(&mut world, &registry, toml_str).unwrap_err();
    assert!(matches!(error, NodeError::UnclaimedScriptFields { .. }));
    assert_eq!(world.alive_count(), 0);
}

/// Instantiating a node asset whose script holds a node-ref pointing at a
/// sibling node in the same asset must rewrite the stored authoring UUID to
/// the sibling's freshly-spawned NodeId, so the reference resolves inside the
/// new instance instead of dangling on the unused authoring UUID.
#[cfg(feature = "managed-scripting")]
#[test]
fn instantiate_remaps_node_ref_to_freshly_spawned_sibling() {
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    // The script type "RefHolder" has a single node-ref field "TargetNode"
    // occupying a 16-byte UUID slot (tag 18), mirroring the C# generator.
    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0001_u64, // arbitrary; only the name mapping is exercised here
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "TargetNode".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    });
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    install_script_field_map(&mut world, field_map);
    let registry = setup_registry();

    // Two sibling nodes; the parent's RefHolder script references the child by
    // its AUTHORING NodeId. Both nodes get fresh NodeIds on instantiate.
    let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
    let child_authoring = "00000000-0000-0000-0000-0000000000b0";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{child_authoring}"

[[node]]
id = "{child_authoring}"
name = "Child"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    // The fresh NodeId the child was actually spawned with.
    let child_authoring_uuid = Uuid::parse_str(child_authoring).unwrap();
    let child_entity = result.source_entities[&child_authoring_uuid];
    let child_new_id = world
        .get_entity_id(child_entity)
        .expect("spawned child must have a NodeId");

    // Sanity: the fresh id must differ from the authoring id (it was reassigned).
    assert_ne!(child_new_id, child_authoring_uuid);

    // The parent's stored ref must now equal the child's fresh NodeId.
    let parent_authoring_uuid = Uuid::parse_str(parent_authoring).unwrap();
    let parent_entity = result.source_entities[&parent_authoring_uuid];
    let pending = world
        .get_component::<PendingScriptFields>(parent_entity)
        .expect("parent must have PendingScriptFields");
    let parsed = acacia_binary::binary_value::decode_table(
        &pending.scripts["RefHolder"],
    )
    .unwrap();
    assert_eq!(
        parsed["TargetNode"].as_str(),
        Some(child_new_id.to_string().as_str()),
        "node ref must be remapped to the child's freshly-spawned NodeId"
    );
}

/// A node ref pointing OUTSIDE the asset (an authoring UUID not present among
/// the instantiated nodes) is left untouched — there is nothing to remap it to.
#[cfg(feature = "managed-scripting")]
#[test]
fn instantiate_leaves_external_node_ref_untouched() {
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0002_u64,
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "TargetNode".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    });
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    install_script_field_map(&mut world, field_map);
    let registry = setup_registry();

    let external = "00000000-0000-0000-0000-0000000000ff";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "External Ref Asset"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000a0"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{external}"
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    let root_authoring = Uuid::parse_str("00000000-0000-0000-0000-0000000000a0").unwrap();
    let root_entity = result.source_entities[&root_authoring];
    let pending = world
        .get_component::<PendingScriptFields>(root_entity)
        .expect("root must have PendingScriptFields");
    let parsed = acacia_binary::binary_value::decode_table(
        &pending.scripts["RefHolder"],
    )
    .unwrap();
    assert_eq!(
        parsed["TargetNode"].as_str(),
        Some(external),
        "external node ref must be left untouched"
    );
}

/// Instantiating a node asset whose script holds a `List<Node>` (or `Node[]`)
/// pointing at sibling nodes must rewrite every in-asset authoring UUID stored
/// in the dynamic collection to the sibling's freshly-spawned NodeId, while
/// leaving a ref to a node outside the asset untouched. This is the dynamic-
/// collection counterpart of the fixed node-ref remap.
#[cfg(feature = "managed-scripting")]
#[test]
fn instantiate_remaps_node_ref_collection_elements() {
    use acacia_scripting_core::field_map::{
        DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    // The script type "RefListHolder" has one dynamic list field "Targets"
    // whose elements are node refs (kind = List, element tag 18), mirroring the
    // C# generator's classification of `List<Node>`.
    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0003_u64,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: FIELD_TAG_NODE_REF,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    });
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefListHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    install_script_field_map(&mut world, field_map);
    let registry = setup_registry();

    // Parent references two siblings by authoring id plus one external id that
    // is not part of this asset.
    let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
    let child_a_authoring = "00000000-0000-0000-0000-0000000000b0";
    let child_b_authoring = "00000000-0000-0000-0000-0000000000c0";
    let external = "00000000-0000-0000-0000-0000000000ff";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref List Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefListHolder]
Targets = ["{child_a_authoring}", "{external}", "{child_b_authoring}"]

[[node]]
id = "{child_a_authoring}"
name = "ChildA"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "{child_b_authoring}"
name = "ChildB"
order = 2
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    let child_a_uuid = Uuid::parse_str(child_a_authoring).unwrap();
    let child_b_uuid = Uuid::parse_str(child_b_authoring).unwrap();
    let child_a_new = world
        .get_entity_id(result.source_entities[&child_a_uuid])
        .expect("child A must have a NodeId");
    let child_b_new = world
        .get_entity_id(result.source_entities[&child_b_uuid])
        .expect("child B must have a NodeId");
    assert_ne!(child_a_new, child_a_uuid);
    assert_ne!(child_b_new, child_b_uuid);

    let parent_uuid = Uuid::parse_str(parent_authoring).unwrap();
    let parent_entity = result.source_entities[&parent_uuid];
    let pending = world
        .get_component::<PendingScriptFields>(parent_entity)
        .expect("parent must have PendingScriptFields");
    let parsed = acacia_binary::binary_value::decode_table(
        &pending.scripts["RefListHolder"],
    )
    .unwrap();
    let targets = parsed["Targets"]
        .as_array()
        .expect("Targets must be an array");
    let actual: Vec<&str> = targets.iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        actual,
        vec![
            child_a_new.to_string().as_str(),
            external,
            child_b_new.to_string().as_str(),
        ],
        "in-asset node-ref elements must be remapped to fresh NodeIds; the external ref stays"
    );
}

/// Remapping covers dotted fixed fields, direct-ref collections and dictionary
/// shapes, and aggregate element/key/value leaves while leaving external ids,
/// malformed strings, and tag-17 asset refs intact.
#[cfg(feature = "managed-scripting")]
#[test]
fn remap_node_ref_fields_walks_direct_and_aggregate_shapes() {
    use acacia_scripting_core::field_map::{
        AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry,
        FieldMapResource, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_F32, DYNAMIC_TAG_I32,
        DYNAMIC_TAG_STRING, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
    };

    let dynamic = |name: &str, kind, element_tag, key_tag, value_tag| DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind,
        element_tag,
        key_tag,
        value_tag,
        name: name.to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0004,
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "Nested.Target".to_owned(),
        }],
        dynamic_fields: vec![
            dynamic("NodeSet", DynamicFieldKind::Set, FIELD_TAG_NODE_REF, 0, 0),
            dynamic(
                "NodesByName",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_NODE_REF,
            ),
            dynamic(
                "NodesById",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_I32,
                FIELD_TAG_NODE_REF,
            ),
            dynamic("AssetSet", DynamicFieldKind::Set, FIELD_TAG_ASSET_REF, 0, 0),
            dynamic(
                "AssetsByName",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_ASSET_REF,
            ),
            DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "AggregateArray".to_owned(),
                element_layout: vec![
                    AggregateLeaf {
                        path: "Target".to_owned(),
                        tag: FIELD_TAG_NODE_REF,
                        former_names: Vec::new(),
                    },
                    AggregateLeaf {
                        path: "Weight".to_owned(),
                        tag: DYNAMIC_TAG_F32,
                        former_names: Vec::new(),
                    },
                ],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Set,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "AggregateSet".to_owned(),
                element_layout: vec![AggregateLeaf {
                    path: "Nested.Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    former_names: Vec::new(),
                }],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_AGGREGATE,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                name: "AggregateMap".to_owned(),
                element_layout: Vec::new(),
                key_layout: vec![AggregateLeaf {
                    path: "Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    former_names: Vec::new(),
                }],
                value_layout: vec![AggregateLeaf {
                    path: "Nested.Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    former_names: Vec::new(),
                }],
            },
        ],
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    });
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("MapSetRefs".to_owned(), 0xF00D_0004);

    let mut world = setup_world();
    let mut reference_fields = acacia_scripting_core::ScriptReferenceFieldRegistry::new();
    acacia_scripting_core::field_map::replace_script_reference_fields(
        &mut reference_fields,
        None,
        &field_map,
    )
    .unwrap();
    world.insert_resource(reference_fields);

    let authored = Uuid::parse_str("00000000-0000-0000-0000-0000000000a1").unwrap();
    let spawned = Uuid::parse_str("10000000-0000-0000-0000-0000000000a1").unwrap();
    let external = Uuid::parse_str("00000000-0000-0000-0000-0000000000ff").unwrap();
    let mut remap = HashMap::new();
    remap.insert(authored, spawned);

    let mut fields: acacia_binary::Value = toml::from_str(&format!(
        r#"
Nested = {{ Target = "{authored}" }}
NodeSet = ["{authored}", "{external}", "not-a-uuid"]
NodesByName = {{ internal = "{authored}", external = "{external}" }}
NodesById = [[1, "{authored}"], [2, "{external}"]]
AssetSet = ["{authored}"]
AssetsByName = {{ asset = "{authored}" }}
AggregateArray = [{{ Target = "{authored}", Weight = 1.0 }}, {{ Target = "{external}", Weight = 2.0 }}]
AggregateSet = [{{ Nested = {{ Target = "{authored}" }} }}]
AggregateMap = [{{ Key = {{ Target = "{authored}" }}, Value = {{ Nested = {{ Target = "{authored}" }} }} }}]
"#
    ))
    .unwrap();

    remap_node_ref_fields(&world, Uuid::nil(), "MapSetRefs", &mut fields, &remap).unwrap();

    let table = fields.as_table().unwrap();
    assert_eq!(
        table["Nested"].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str()),
        "dotted fixed node-ref metadata must traverse an authored nested value table"
    );
    let node_set = table["NodeSet"].as_array().unwrap();
    assert_eq!(node_set[0].as_str(), Some(spawned.to_string().as_str()));
    assert_eq!(node_set[1].as_str(), Some(external.to_string().as_str()));
    assert_eq!(node_set[2].as_str(), Some("not-a-uuid"));

    let by_name = table["NodesByName"].as_table().unwrap();
    assert_eq!(
        by_name["internal"].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        by_name["external"].as_str(),
        Some(external.to_string().as_str())
    );

    let by_id = table["NodesById"].as_array().unwrap();
    assert_eq!(by_id[0].as_array().unwrap()[0].as_integer(), Some(1));
    assert_eq!(
        by_id[0].as_array().unwrap()[1].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        by_id[1].as_array().unwrap()[1].as_str(),
        Some(external.to_string().as_str())
    );

    assert_eq!(
        table["AssetSet"].as_array().unwrap()[0].as_str(),
        Some(authored.to_string().as_str())
    );
    assert_eq!(
        table["AssetsByName"].as_table().unwrap()["asset"].as_str(),
        Some(authored.to_string().as_str())
    );

    let aggregate_array = table["AggregateArray"].as_array().unwrap();
    assert_eq!(
        aggregate_array[0].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        aggregate_array[1].as_table().unwrap()["Target"].as_str(),
        Some(external.to_string().as_str())
    );
    assert_eq!(
        aggregate_array[0].as_table().unwrap()["Weight"].as_float(),
        Some(1.0)
    );

    let aggregate_set = table["AggregateSet"].as_array().unwrap();
    assert_eq!(
        aggregate_set[0].as_table().unwrap()["Nested"]
            .as_table()
            .unwrap()["Target"]
            .as_str(),
        Some(spawned.to_string().as_str())
    );

    let aggregate_map = table["AggregateMap"].as_array().unwrap();
    let row = aggregate_map[0].as_table().unwrap();
    assert_eq!(
        row["Key"].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str()),
        "aggregate dictionary keys may carry remapped node-ref leaves"
    );
    assert_eq!(
        row["Value"].as_table().unwrap()["Nested"]
            .as_table()
            .unwrap()["Target"]
            .as_str(),
        Some(spawned.to_string().as_str()),
        "aggregate dictionary values must remap nested node-ref leaves"
    );
}
