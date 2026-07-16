use super::*;

#[test]
fn cloned_reference_table_binds_before_save_without_managed_awake() {
    use std::collections::BTreeMap;

    const REFERENCE_TYPE: u64 = 0xc10e_5a0e;
    const SCRIPT_NAME: &str = "Game.CloneSaveOwner";

    let script_type = script_type_id_from_name(SCRIPT_NAME);
    let mut field_map = acacia_scripting_core::field_map::FieldMapResource::from_metadata(
        acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(
            acacia_scripting_core::field_map::FieldMapMetadata {
                script_types: vec![acacia_scripting_core::field_map::FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: script_type,
                    layout_fingerprint: 0,
                    type_aliases: Vec::new(),
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![acacia_scripting_core::field_map::FieldEntry {
                        replication: Default::default(),
                        type_tag: acacia_scripting_core::field_map::FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Root".to_owned(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                }],
                reference_types: vec![acacia_scripting_core::field_map::ReferenceTypeEntry {
                    full_name: "Game.CloneSaveReference".to_owned(),
                    factory_eligible: true,
                    field_blob: acacia_scripting_core::field_map::FieldBlobEntry {
                        network_schema_id: 0,
                        type_id: REFERENCE_TYPE,
                        layout_fingerprint: 0,
                        type_aliases: Vec::new(),
                        blob_size: 0,
                        blob_alignment: 1,
                        fields: Vec::new(),
                        dynamic_fields: Vec::new(),
                        default_blob: Vec::new(),
                        dynamic_defaults: Vec::new(),
                    },
                }],
                reference_contracts: vec![acacia_scripting_core::field_map::ReferenceContract {
                    declared_type: "Game.CloneSaveReference".to_owned(),
                    implementers: vec![acacia_scripting_core::field_map::ReferenceImplementer {
                        full_name: "Game.CloneSaveReference".to_owned(),
                        type_id: REFERENCE_TYPE,
                    }],
                }],
                reference_bindings: vec![acacia_scripting_core::field_map::ReferenceBinding {
                    owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Script,
                    owner_type_id: script_type,
                    field_name: "Root".to_owned(),
                    role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
                    contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
                }],
            },
        )
        .expect("seal clone/save reference metadata"),
    );
    field_map.register_name(SCRIPT_NAME.to_owned(), script_type);
    let mut refs = acacia_node::file::SerializedReferenceTable::new();
    refs.insert(
        1,
        acacia_node::file::SerializedReferenceEntry::new(
            REFERENCE_TYPE,
            Vec::new(),
            BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    let file = acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "clone-save-reference".to_owned(),
            format_version: 1,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ReferenceOwner".to_owned(),
            order: 0,
            parent: None,
            dimension: Some("general".to_owned()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::from_iter([(
                SCRIPT_NAME.to_owned(),
                toml::Value::Table(toml::Table::from_iter([(
                    "Root".to_owned(),
                    toml::Value::Integer(1),
                )])),
            )]),
            refs,
            instance: None,
            overrides: None,
        }],
    };

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let loaded = acacia_node::load::load_node_file(&mut app.world, &registry, &file).unwrap();
    let source = loaded.root_entities[0];
    let cloned = app
        .world
        .clone_entity_recursive(source, None, None)
        .unwrap();
    app.world.assign_id(cloned);

    assert_eq!(
        app.world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(cloned)
            .unwrap()
            .entity(),
        Some(cloned)
    );
    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "clone-save-reference",
        &[cloned],
    )
    .expect("clone must save before any managed Awake callback runs");
    assert_eq!(saved.nodes[0].refs.len(), 1);
}
