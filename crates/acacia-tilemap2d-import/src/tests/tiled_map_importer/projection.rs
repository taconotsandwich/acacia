use super::*;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_core::{Color, Color32};
use acacia_node::DescriptorField;
use acacia_node::file::COMPONENT_FIELDS_FIELD;

/// The layout fields of the imported `Tilemap2D`, its layer color and its
/// cells.
#[derive(Debug, PartialEq)]
struct Imported {
    projection: String,
    stagger_axis: String,
    stagger_index: String,
    hex_side_length: i64,
    color: Option<Color>,
    tiles: Vec<TileCell2D>,
}

fn import_orientation(orientation: &str) -> Imported {
    import_map(orientation, |_| {})
}

/// Import a 2x2 map of `orientation`, one tile layer, after `edit` changes
/// its map object.
fn import_map(orientation: &str, edit: impl FnOnce(&mut serde_json::Value)) -> Imported {
    let source_dir = std::env::temp_dir().join(format!("acacia-tiled-projection-source-{}", AssetId::new()));
    let cache_dir = std::env::temp_dir().join(format!("acacia-tiled-projection-cache-{}", AssetId::new()));
    fs::create_dir_all(&source_dir).expect("create source tempdir");
    fs::create_dir_all(&cache_dir).expect("create cache tempdir");
    let image_path = source_dir.join("terrain.png");
    let pixels = vec![255u8; 32 * 32 * 4];
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(&image_path, png).expect("write png");

    let mut map = serde_json::json!({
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
    edit(&mut map);
    let map_path = source_dir.join("level.tmj");
    fs::write(&map_path, serde_json::to_vec(&map).expect("serialize map")).expect("write map");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        map_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TiledMapImporter.execute(&ctx, &mut ()).expect("map import succeeds");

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
    let field = |name: &str| {
        fields
            .get(&FieldId::from_component_field(&tilemap_key, name).to_string())
            .unwrap_or_else(|| panic!("{name} field"))
            .clone()
    };
    let text = |name: &str| field(name).as_str().expect("a string field").to_string();
    let (projection, stagger_axis, stagger_index) = (text("Projection"), text("StaggerAxis"), text("StaggerIndex"));
    let hex_side_length = field("HexSideLength").as_integer().expect("an integer field");
    let color = fields
        .get(&FieldId::from_component_field(&tilemap_key, "Color").to_string())
        .map(|value| Color::decode_field("Tilemap2D", "Color", value).expect("a Color field decodes"));

    let tile_data_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.tilemap.tiledata")
        .expect("tile data output");
    let tile_data_bytes = fs::read(&tile_data_output.output_path).expect("read tile data");
    let mut load_ctx = LoadContext::new(tile_data_output.asset_id);
    let tile_data = TileData2DLoader
        .load(&tile_data_bytes, &mut load_ctx)
        .expect("decode tile data");

    fs::remove_dir_all(source_dir).ok();
    fs::remove_dir_all(cache_dir).ok();

    Imported {
        projection,
        stagger_axis,
        stagger_index,
        hex_side_length,
        color,
        tiles: tile_data.tiles().to_vec(),
    }
}

#[test]
fn orthogonal_maps_emit_projection_and_reverse_rows() {
    let imported = import_orientation("orthogonal");

    assert_eq!(imported.projection, "Orthogonal");
    assert_eq!(imported.tiles, [2, 3, 0, 1].map(TileCell2D::new));
    assert_eq!(
        (imported.stagger_axis.as_str(), imported.stagger_index.as_str()),
        ("Y", "Odd")
    );
    assert_eq!(imported.hex_side_length, 0);
}

#[test]
fn isometric_maps_emit_projection_and_preserve_rows() {
    let imported = import_orientation("isometric");

    assert_eq!(imported.projection, "Isometric");
    assert_eq!(imported.tiles, [0, 1, 2, 3].map(TileCell2D::new));
}

#[test]
fn staggered_and_hexagonal_maps_carry_their_stagger_and_preserve_rows() {
    for (orientation, projection) in [("staggered", "Staggered"), ("hexagonal", "Hexagonal")] {
        for (axis, axis_name) in [("x", "X"), ("y", "Y")] {
            for (index, index_name) in [("odd", "Odd"), ("even", "Even")] {
                let imported = import_map(orientation, |map| {
                    map["staggeraxis"] = axis.into();
                    map["staggerindex"] = index.into();
                    map["hexsidelength"] = 6.into();
                });
                assert_eq!(
                    imported,
                    Imported {
                        projection: projection.to_string(),
                        stagger_axis: axis_name.to_string(),
                        stagger_index: index_name.to_string(),
                        hex_side_length: 6,
                        color: None,
                        tiles: [0, 1, 2, 3].map(TileCell2D::new).to_vec(),
                    },
                    "{orientation} {axis} {index}"
                );
            }
        }
    }
}

#[test]
fn a_tinted_staggered_or_hexagonal_layer_keeps_its_color_beside_the_stagger() {
    for (orientation, projection) in [("staggered", "Staggered"), ("hexagonal", "Hexagonal")] {
        let imported = import_map(orientation, |map| {
            map["staggeraxis"] = "x".into();
            map["staggerindex"] = "even".into();
            map["hexsidelength"] = 6.into();
            map["layers"][0]["tintcolor"] = "#80ff8000".into();
        });
        assert_eq!(
            imported,
            Imported {
                projection: projection.to_string(),
                stagger_axis: "X".to_string(),
                stagger_index: "Even".to_string(),
                hex_side_length: 6,
                color: Some(Color32::new(0xFF, 0x80, 0x00, 0x80).to_color()),
                tiles: [0, 1, 2, 3].map(TileCell2D::new).to_vec(),
            },
            "{orientation}"
        );
    }
}
