use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_script_fields::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_ASSET_REF, FieldBlobEntry,
    FieldEntry, FieldMapResource, reflection::seal_script_layout_fingerprint,
};

const SCRIPT_NAME: &str = "Game.Jukebox";
const MUSIC: &str = "6f1d0c4e-8a3b-4c2d-9e5f-0a1b2c3d4e5f";
const CLIP: &str = "7a2e1d5f-9b4c-4d3e-8f6a-1b2c3d4e5f60";

#[test]
fn scene_assets_stored_under_former_managed_keys_are_collected() {
    let entry = seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x51,
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 16,
        fields: vec![FieldEntry {
            former_names: vec!["Music".to_string()],
            replication: Default::default(),
            type_tag: FIELD_TAG_ASSET_REF,
            ecs_offset: 0,
            name: "MusicLoop".to_string(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            kind: DynamicFieldKind::List,
            replication: Default::default(),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Tracks".to_string(),
            former_names: vec!["Songs".to_string()],
            element_layout: vec![AggregateLeaf {
                path: "Clip".to_string(),
                tag: FIELD_TAG_ASSET_REF,
                former_names: vec!["Sound".to_string()],
            }],
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal the jukebox field-map fixture");
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name(SCRIPT_NAME.to_string(), 0x51);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(field_map);
    let scene = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "{}"
name = "Jukebox"
format_version = {NODE_FORMAT}

[[node]]
id = "{}"
name = "Root"
dimension = "general"

[node.scripts."{SCRIPT_NAME}"]
Music = "{MUSIC}"
Songs = [{{ Sound = "{CLIP}" }}]
"#,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    ))
    .expect("a scene storing former script keys parses");

    let references = crate::scene_assets::collect(&world, &scene, &acacia_node::NodeComponentRegistry::default(), &[]);

    assert_eq!(references, [MUSIC, CLIP]);
}
