use super::*;

#[test]
fn cloned_reference_table_binds_before_save_without_managed_awake() {
    use std::collections::BTreeMap;

    const REFERENCE_TYPE: u64 = 0xc10e_5a0e;
    const SCRIPT_NAME: &str = "Game.CloneSaveOwner";

    let script_type = script_type_id_from_name(SCRIPT_NAME);
    let mut field_map = acacia_script_fields::field_map::FieldMapResource::from_metadata(
        acacia_script_fields::field_map::reflection::seal_field_map_metadata_layout_fingerprints(
            acacia_script_fields::field_map::FieldMapMetadata {
                script_types: vec![acacia_script_fields::field_map::FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: script_type,
                    layout_fingerprint: 0,
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![acacia_script_fields::field_map::FieldEntry {
                        former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: acacia_script_fields::field_map::FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Root".to_owned(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                }],
                reference_types: vec![acacia_script_fields::field_map::ReferenceTypeEntry {
                    full_name: "Game.CloneSaveReference".to_owned(),
                    factory_eligible: true,
                    field_blob: acacia_script_fields::field_map::FieldBlobEntry {
                        network_schema_id: 0,
                        type_id: REFERENCE_TYPE,
                        layout_fingerprint: 0,
                        blob_size: 0,
                        blob_alignment: 1,
                        fields: Vec::new(),
                        dynamic_fields: Vec::new(),
                        default_blob: Vec::new(),
                        dynamic_defaults: Vec::new(),
                    },
                }],
                reference_contracts: vec![acacia_script_fields::field_map::ReferenceContract {
                    declared_type: "Game.CloneSaveReference".to_owned(),
                    implementers: vec![acacia_script_fields::field_map::ReferenceImplementer {
                        full_name: "Game.CloneSaveReference".to_owned(),
                        type_id: REFERENCE_TYPE,
                    }],
                }],
                reference_bindings: vec![acacia_script_fields::field_map::ReferenceBinding {
                    owner_kind: acacia_script_fields::field_map::SerializedTypeOwnerKind::Script,
                    owner_type_id: script_type,
                    field_name: "Root".to_owned(),
                    role: acacia_script_fields::field_map::ReferenceFieldRole::Fixed,
                    contract_id: acacia_script_fields::field_map::ReferenceContractId(0),
                }],
            },
        )
        .expect("seal clone/save reference metadata"),
    );
    field_map.register_name(SCRIPT_NAME.to_owned(), script_type);
    let mut refs = acacia_node::file::SerializedReferenceTable::new();
    refs.insert(
        1,
        acacia_node::file::SerializedReferenceEntry::new(REFERENCE_TYPE, Vec::new(), BTreeMap::new()).unwrap(),
    )
    .unwrap();
    let file = acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "clone-save-reference".to_owned(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ReferenceOwner".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::from_iter([(
                SCRIPT_NAME.to_owned(),
                acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                    "Root".to_owned(),
                    acacia_binary::Value::Integer(1),
                )])),
            )]),
            refs,
            instance: None,
            overrides: None,
        }],
    };

    let mut app = acacia_app::App::new();
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let loaded = acacia_node::load::components::load_node_file(&mut app.world, &registry, &file).unwrap();
    let source = loaded.root_entities[0];
    let cloned = app.world.clone_entity_recursive(source, None).unwrap();
    app.world.assign_id(cloned);

    assert_eq!(
        app.world
            .get_component::<acacia_script_fields::ScriptReferenceTable>(cloned)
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
