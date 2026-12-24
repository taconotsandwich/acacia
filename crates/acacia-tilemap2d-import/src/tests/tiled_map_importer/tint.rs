use super::*;

use acacia_core::{Color, Color32};
use acacia_node::DescriptorField;
use acacia_node::file::COMPONENT_FIELDS_FIELD;

use super::support::{TMJ_TWO_TILE_LAYERS, make_ctx, make_temp_dir, write_solid_png};

/// The `Color` field of each imported Tilemap node, by node name, when the
/// `ground` layer carries `tintcolor` and the `decor` layer none.
fn imported_tilemap_colors(tintcolor: &str) -> Vec<(String, Option<Color>)> {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    write_solid_png(&dir.join("terrain.png"), 32, 32, [255, 255, 255, 255]);
    let mut map: serde_json::Value = serde_json::from_str(TMJ_TWO_TILE_LAYERS).expect("parse fixture");
    map["layers"][0]["tintcolor"] = serde_json::Value::String(tintcolor.to_string());
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, serde_json::to_vec(&map).expect("serialize map")).expect("write tmj");

    let ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.execute(&ctx, &mut ()).expect("import");
    let node_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.node.nodeasset")
        .expect("node output");
    let node_file = read_packed_node(Path::new(&node_output.output_path));
    fs::remove_dir_all(dir).ok();
    fs::remove_dir_all(cache_dir).ok();

    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap2D").expect("descriptor key");
    let color_key = FieldId::from_component_field(&tilemap_key, "Color").to_string();
    node_file
        .nodes
        .iter()
        .filter_map(|node| {
            let fields = node
                .components
                .get(&tilemap_key.descriptor_id().to_string())?
                .get(COMPONENT_FIELDS_FIELD)
                .and_then(acacia_binary::Value::as_table)
                .expect("component fields");
            let color = fields
                .get(&color_key)
                .map(|value| Color::decode_field("Tilemap2D", "Color", value).expect("a Color field decodes"));
            Some((node.name.to_string(), color))
        })
        .collect()
}

#[test]
fn a_layer_tintcolor_becomes_its_tilemap_color_and_an_untinted_layer_has_none() {
    let colors = imported_tilemap_colors("#80ff8000");
    let tint = Color32::new(0xFF, 0x80, 0x00, 0x80).to_color();
    assert_eq!(
        colors,
        [("ground_ts1".to_string(), Some(tint)), ("decor_ts1".to_string(), None)]
    );

    let colors = imported_tilemap_colors("#336699");
    assert_eq!(colors[0].1, Some(Color32::new(0x33, 0x66, 0x99, 255).to_color()));
}

#[test]
fn a_tintcolor_that_is_not_a_tiled_color_fails_the_import() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    write_solid_png(&dir.join("terrain.png"), 32, 32, [255, 255, 255, 255]);
    let mut map: serde_json::Value = serde_json::from_str(TMJ_TWO_TILE_LAYERS).expect("parse fixture");
    map["layers"][1]["tintcolor"] = serde_json::Value::String("#12345".to_string());
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, serde_json::to_vec(&map).expect("serialize map")).expect("write tmj");

    let error = TiledMapImporter
        .execute(&make_ctx(&map_path, &cache_dir), &mut ())
        .expect_err("a bad tintcolor is refused");
    fs::remove_dir_all(dir).ok();
    fs::remove_dir_all(cache_dir).ok();
    assert!(error.to_string().contains("layer.tintcolor"), "{error}");
}
