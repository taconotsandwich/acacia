use super::*;

use super::support::{make_ctx, make_temp_dir, write_solid_png};

// -----------------------------------------------------------------------
// Test 4: External tileset ref records input dependency for tsj
// -----------------------------------------------------------------------

#[test]
fn external_tileset_ref_records_input_dependency_for_tsj() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // Write a fake terrain.tsj file.
    let tsj_content = r#"{
            "name": "Terrain",
            "tilewidth": 16,
            "tileheight": 16,
            "tilecount": 4,
            "columns": 2,
            "image": "terrain.png",
            "imagewidth": 32,
            "imageheight": 32,
            "tiles": []
        }"#;
    fs::write(dir.join("terrain.tsj"), tsj_content).expect("write tsj");
    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4,
            "height": 4,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [{"firstgid": 1, "source": "terrain.tsj"}],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 4,
                "height": 4,
                "data": [0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]
            }]
        }"#;
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    // Verify input_files_for records the tsj dependency.
    let input_files = TiledMapImporter.input_files_for(&map_path, &dir);
    assert!(
        input_files.iter().any(|p| p.ends_with("terrain.tsj")),
        "input_files_for should include terrain.tsj, got: {input_files:?}"
    );

    // Run the importer. External tilesets currently resolve to no
    // usable data (full external-tileset parsing is a follow-on), so
    // multi-tileset dispatch emits no Tilemap node for layers that
    // reference only external tilesets. The import must still succeed,
    // the .tsj dependency must be recorded, and the .node file must
    // parse cleanly.
    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    // The Node output should exist and parse.
    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Node")
        .unwrap();
    let node_text = String::from_utf8(fs::read(&node_output.output_path).unwrap()).unwrap();
    let node_file: NodeFile = acacia_node::parse_node_file(&node_text).expect("parse node toml");
    acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");

    // No Tilemap child node should be emitted, because the only tileset
    // is external/unresolved and so contributes no per-tileset slice.
    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap")
        .unwrap()
        .descriptor_id()
        .to_string();
    assert!(
        node_file
            .nodes
            .iter()
            .all(|n| !n.components.contains_key(&tilemap_key)),
        "external-only tileset should not produce a Tilemap node (full external \
             tileset support is a follow-on)"
    );

    // No TileData output should be emitted either.
    let tiledata_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "TileData")
        .count();
    assert_eq!(
        tiledata_count, 0,
        "external-only tileset should not emit any TileData blobs"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
