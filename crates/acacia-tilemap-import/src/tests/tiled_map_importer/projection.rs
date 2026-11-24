use super::*;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_node::file::COMPONENT_FIELDS_FIELD;

fn import_orientation(orientation: &str) -> (String, Vec<TileCell>) {
    let source_dir =
        std::env::temp_dir().join(format!("acacia-tiled-projection-source-{}", AssetId::new()));
    let cache_dir =
        std::env::temp_dir().join(format!("acacia-tiled-projection-cache-{}", AssetId::new()));
    fs::create_dir_all(&source_dir).expect("create source tempdir");
    fs::create_dir_all(&cache_dir).expect("create cache tempdir");
    let image_path = source_dir.join("terrain.png");
    let pixels = vec![255u8; 32 * 32 * 4];
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(&image_path, png).expect("write png");

    let map = serde_json::json!({
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": orientation,
        "renderorder": "right-down",
        "width": 2,
        "height": 2,
        "tilewidth": 16,
        "tileheight": 16,
        "infinite": false,
        "tilesets": [{
            "firstgid": 1,
            "name": "Terrain",
            "tilewidth": 16,
            "tileheight": 16,
            "tilecount": 4,
            "columns": 2,
            "image": "terrain.png",
            "imagewidth": 32,
            "imageheight": 32
        }],
        "layers": [{
            "type": "tilelayer",
            "id": 1,
            "name": "ground",
            "width": 2,
            "height": 2,
            "encoding": "csv", "data": [1, 2, 3, 4]
        }]
    });
    let map_path = source_dir.join("level.tmj");
    fs::write(&map_path, serde_json::to_vec(&map).expect("serialize map")).expect("write map");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        map_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect("map import succeeds");

    let node_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.node.nodeasset")
        .expect("node output");
    let node_file = read_packed_node(Path::new(&node_output.output_path));
    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap2D").expect("descriptor key");
    let component = node_file.nodes[1]
        .components
        .get(&tilemap_key.descriptor_id().to_string())
        .expect("tilemap component");
    let fields = component
        .get(COMPONENT_FIELDS_FIELD)
        .and_then(acacia_binary::Value::as_table)
        .expect("component fields");
    let projection_key = FieldId::from_component_field(&tilemap_key, "Projection").to_string();
    let projection = fields
        .get(&projection_key)
        .and_then(acacia_binary::Value::as_str)
        .expect("projection field")
        .to_string();

    let tile_data_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.tilemap.tiledata")
        .expect("tile data output");
    let tile_data_bytes = fs::read(&tile_data_output.output_path).expect("read tile data");
    let mut load_ctx = LoadContext::new(tile_data_output.asset_id);
    let tile_data = TileDataLoader
        .load(&tile_data_bytes, &mut load_ctx)
        .expect("decode tile data");

    fs::remove_dir_all(source_dir).ok();
    fs::remove_dir_all(cache_dir).ok();

    (projection, tile_data.tiles().to_vec())
}

#[test]
fn orthogonal_maps_emit_projection_and_reverse_rows() {
    let (projection, tiles) = import_orientation("orthogonal");

    assert_eq!(projection, "Orthogonal");
    assert_eq!(tiles, [2, 3, 0, 1].map(TileCell::new));
}

#[test]
fn isometric_maps_emit_projection_and_preserve_rows() {
    let (projection, tiles) = import_orientation("isometric");

    assert_eq!(projection, "Isometric");
    assert_eq!(tiles, [0, 1, 2, 3].map(TileCell::new));
}
