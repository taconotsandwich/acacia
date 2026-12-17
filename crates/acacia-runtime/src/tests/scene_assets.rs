use acacia_core::AssetId;
use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_script_fields::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_ASSET_REF, FieldBlobEntry,
    FieldEntry, FieldMapResource, reflection::seal_script_layout_fingerprint,
};

const SCRIPT_NAME: &str = "Game.Jukebox";
const MUSIC: &str = "6f1d0c4e-8a3b-4c2d-9e5f-0a1b2c3d4e5f";
const CLIP: &str = "7a2e1d5f-9b4c-4d3e-8f6a-1b2c3d4e5f60";

/// A world whose field map knows the `Game.Jukebox` script: a `MusicLoop`
/// asset reference (formerly `Music`) and a `Tracks` list (formerly `Songs`)
/// of aggregates holding a `Clip` reference (formerly `Sound`).
fn jukebox_world() -> acacia_ecs::World {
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
    world
}

/// A scene whose jukebox stores `music` and `clip` under the former keys.
fn jukebox_scene(music: &str, clip: &str) -> acacia_node::NodeFile {
    acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "{}"
name = "Jukebox"
format_version = {NODE_FORMAT}

[[node]]
id = "{}"
name = "Root"
dimension = "general"

[node.scripts."{SCRIPT_NAME}"]
Music = "{music}"
Songs = [{{ Sound = "{clip}" }}]
"#,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    ))
    .expect("a scene storing former script keys parses")
}

fn collect(world: &acacia_ecs::World, scene: &acacia_node::NodeFile) -> Vec<String> {
    crate::scene_assets::collect(world, scene, &acacia_node::NodeComponentRegistry::default(), &[])
}

#[test]
fn scene_assets_stored_under_former_managed_keys_are_collected() {
    assert_eq!(collect(&jukebox_world(), &jukebox_scene(MUSIC, CLIP)), [MUSIC, CLIP]);
}

/// An asset server whose catalog records `MUSIC` as a `MixSettings` data
/// asset and `CLIP` as an audio clip.
fn catalog_server() -> acacia_loader::AssetServer {
    let catalog = acacia_loader::catalog::TomlCatalog::from_toml(&format!(
        r#"schema = {schema}
[[groups]]
id = 1
file = "resident.bin"
compression = "none"
[[entries]]
asset_id = "{MUSIC}"
type_name = "{DATA_TYPE}"
content_group = 1
offset = 0
compressed_size = 0
uncompressed_size = 0
keys = ["project://assets/mix.acaciadata"]
[[entries]]
asset_id = "{CLIP}"
type_name = "AudioClip"
content_group = 1
offset = 0
compressed_size = 0
uncompressed_size = 0
keys = ["project://assets/clip.ogg"]
"#,
        schema = acacia_loader::catalog::TOML_CATALOG_SCHEMA,
    ))
    .expect("the fixture catalog parses");
    let mut server = acacia_loader::AssetServer::new();
    server.add_catalog(catalog);
    server
}

const DATA_TYPE: &str = "MixSettings";

/// A scene never waits on a data asset: its owner is the data store, which
/// reads it at boot, so the reference collector leaves out every reference
/// whose catalog type is a registered managed data type.
#[test]
fn references_to_registered_managed_data_assets_are_left_out() {
    let mut world = jukebox_world();
    world.insert_resource(catalog_server());
    let mut store = acacia_scripting_core::data_store::DataAssetStore::new();
    store.register_type(0x7, DATA_TYPE.to_string());
    world.insert_resource(store);

    assert_eq!(collect(&world, &jukebox_scene(MUSIC, CLIP)), [CLIP]);
}

/// Without a registered data type of that name the reference stays, and so
/// does one the catalog does not know: readiness still reports both.
#[test]
fn unregistered_and_unknown_references_are_kept() {
    let mut world = jukebox_world();
    world.insert_resource(catalog_server());
    world.insert_resource(acacia_scripting_core::data_store::DataAssetStore::new());
    assert_eq!(collect(&world, &jukebox_scene(MUSIC, CLIP)), [MUSIC, CLIP]);

    let unknown = AssetId::new().to_string();
    let mut store = acacia_scripting_core::data_store::DataAssetStore::new();
    store.register_type(0x7, DATA_TYPE.to_string());
    world.insert_resource(store);
    assert_eq!(
        collect(&world, &jukebox_scene(&unknown, CLIP)),
        [unknown.as_str(), CLIP]
    );
}
