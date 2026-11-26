use super::*;

use super::support::{make_ctx, make_temp_dir, write_solid_png};

// Test 13: Multi-tileset GID dispatch — one tile layer with GIDs that
// span two embedded tilesets emits one TileData + one Tilemap child node
// per tileset that contributed at least one cell.
// -----------------------------------------------------------------------

const TMJ_TWO_TILESETS_ONE_LAYER: &str = r#"{
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4,
        "height": 1,
        "tilewidth": 16,
        "tileheight": 16,
        "infinite": false,
        "tilesets": [
            {
                "firstgid": 1,
                "name": "TerrainA",
                "tilewidth": 16,
                "tileheight": 16,
                "tilecount": 4,
                "columns": 2,
                "image": "terrain_a.png",
                "imagewidth": 32,
                "imageheight": 32,
                "tiles": []
            },
            {
                "firstgid": 5,
                "name": "TerrainB",
                "tilewidth": 16,
                "tileheight": 16,
                "tilecount": 4,
                "columns": 2,
                "image": "terrain_b.png",
                "imagewidth": 32,
                "imageheight": 32,
                "tiles": []
            }
        ],
        "layers": [
            {
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 4,
                "height": 1,
                "encoding": "csv", "data": [1, 5, 0, 8]
            }
        ]
    }"#;

#[test]
fn tile_layer_dispatches_across_multiple_tilesets() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain_a.png"), 32, 32, [80, 160, 80, 255]);
    write_solid_png(&dir.join("terrain_b.png"), 32, 32, [200, 80, 80, 255]);
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, TMJ_TWO_TILESETS_ONE_LAYER).expect("write tmj");

    let ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    // Two TileData outputs: one for each tileset that contributed.
    let tiledata_outputs: Vec<&ImportOutput> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.tilemap.tiledata")
        .collect();
    assert_eq!(
        tiledata_outputs.len(),
        2,
        "expected 2 TileData outputs (one per tileset slice)"
    );

    // Every tileset uses `tile_data/{layer_id}/{first_gid}.acaciadata`.
    let ts_a_output = result
        .outputs
        .iter()
        .find(|o| {
            o.type_name == "acacia.tilemap.tiledata"
                && o.subasset.as_deref() == Some("tile_data/1/1.acaciadata")
        })
        .expect("tile_data/1/1.acaciadata (first tileset) output");
    let ts_b_output = result
        .outputs
        .iter()
        .find(|o| {
            o.type_name == "acacia.tilemap.tiledata"
                && o.subasset.as_deref() == Some("tile_data/1/5.acaciadata")
        })
        .expect("tile_data/1/5.acaciadata (second tileset) output");

    // Decode both blobs through the production loader.
    let ts_a_bytes = fs::read(&ts_a_output.output_path).expect("read ts_a bin");
    let mut lctx_a = LoadContext::new(AssetId::new());
    let ts_a_data = TileDataLoader
        .load(&ts_a_bytes, &mut lctx_a)
        .expect("load ts_a");
    // Layer data: [1, 5, 0, 8]
    //  - GID 1 -> local 0 in tileset A (first_gid=1)
    //  - GID 5 -> belongs to tileset B → empty in A's slice
    //  - GID 0 -> empty
    //  - GID 8 -> belongs to tileset B → empty in A's slice
    assert_eq!(
        ts_a_data.tiles(),
        vec![
            TileCell::new(0),
            TileCell::EMPTY,
            TileCell::EMPTY,
            TileCell::EMPTY,
        ],
        "tileset A slice should carry only the GID=1 cell"
    );

    let ts_b_bytes = fs::read(&ts_b_output.output_path).expect("read ts_b bin");
    let mut lctx_b = LoadContext::new(AssetId::new());
    let ts_b_data = TileDataLoader
        .load(&ts_b_bytes, &mut lctx_b)
        .expect("load ts_b");
    // Layer data: [1, 5, 0, 8]
    //  - GID 1 -> belongs to tileset A → empty in B's slice
    //  - GID 5 -> local 0 in tileset B (first_gid=5)
    //  - GID 0 -> empty
    //  - GID 8 -> local 3 in tileset B
    assert_eq!(
        ts_b_data.tiles(),
        vec![
            TileCell::EMPTY,
            TileCell::new(0),
            TileCell::EMPTY,
            TileCell::new(3),
        ],
        "tileset B slice should carry the GID=5 and GID=8 cells"
    );

    // The packed Node output should contain two child Tilemap nodes for the same
    // source layer, each referencing the right Tileset + TileData handle.
    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.node.nodeasset")
        .expect("Node output");
    let node_file = read_packed_node(Path::new(&node_output.output_path));
    acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");

    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap2D")
        .unwrap()
        .descriptor_id()
        .to_string();
    let tilemap_nodes: Vec<_> = node_file
        .nodes
        .iter()
        .filter(|n| n.components.contains_key(&tilemap_key))
        .collect();
    assert_eq!(
        tilemap_nodes.len(),
        2,
        "expected two Tilemap child nodes (one per tileset slice)"
    );

    // Every child gets the `_ts{first_gid}` suffix.
    let ground_node = tilemap_nodes
        .iter()
        .find(|n| n.name == "ground_ts1".into())
        .expect("'ground_ts1' child node");
    let ground_ts5_node = tilemap_nodes
        .iter()
        .find(|n| n.name == "ground_ts5".into())
        .expect("'ground_ts5' child node");

    // Both children parent to the root.
    let root_id = node_file.nodes[0].id;
    assert_eq!(ground_node.parent, Some(root_id));
    assert_eq!(ground_ts5_node.parent, Some(root_id));

    // Their Tilemap components should point at distinct tileset + tile
    // data asset ids, matching the per-tileset subasset outputs.
    let tileset_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.render2d.Tilemap2D").unwrap(),
        "Tileset",
    )
    .to_string();
    let tile_data_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.render2d.Tilemap2D").unwrap(),
        "TileData",
    )
    .to_string();

    let ground_fields = ground_node
        .components
        .get(&tilemap_key)
        .unwrap()
        .get("fields")
        .and_then(|v| v.as_table())
        .expect("ground fields table");
    let ground_ts5_fields = ground_ts5_node
        .components
        .get(&tilemap_key)
        .unwrap()
        .get("fields")
        .and_then(|v| v.as_table())
        .expect("ground_ts5 fields table");

    let ground_tile_data_id = ground_fields
        .get(&tile_data_field)
        .and_then(|v| v.as_str())
        .expect("ground TileData field");
    let ground_ts5_tile_data_id = ground_ts5_fields
        .get(&tile_data_field)
        .and_then(|v| v.as_str())
        .expect("ground_ts5 TileData field");
    assert_eq!(
        ground_tile_data_id,
        ts_a_output.asset_id.to_string(),
        "primary node's TileData handle should reference tileset A's blob"
    );
    assert_eq!(
        ground_ts5_tile_data_id,
        ts_b_output.asset_id.to_string(),
        "secondary node's TileData handle should reference tileset B's blob"
    );

    let ground_tileset_id = ground_fields
        .get(&tileset_field)
        .and_then(|v| v.as_str())
        .expect("ground Tileset field");
    let ground_ts5_tileset_id = ground_ts5_fields
        .get(&tileset_field)
        .and_then(|v| v.as_str())
        .expect("ground_ts5 Tileset field");
    assert_ne!(
        ground_tileset_id, ground_ts5_tileset_id,
        "the two child nodes should reference different Tileset asset ids"
    );
    assert_ne!(
        ground_tileset_id,
        AssetId::NIL.to_string(),
        "primary tileset should be a real (non-NIL) asset id"
    );
    assert_ne!(
        ground_ts5_tileset_id,
        AssetId::NIL.to_string(),
        "secondary tileset should be a real (non-NIL) asset id"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn tile_layer_dispatches_across_embedded_and_external_tilesets() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    write_solid_png(&dir.join("embedded.png"), 16, 16, [80, 160, 80, 255]);
    write_solid_png(&dir.join("external.png"), 16, 16, [200, 80, 80, 255]);
    fs::write(
        dir.join("external.tsj"),
        r#"{
            "version": "1.10",
            "name": "External",
            "tilewidth": 8,
            "tileheight": 8,
            "tilecount": 4,
            "columns": 2,
            "image": "external.png"
        }"#,
    )
    .expect("write external tileset");

    let map_path = dir.join("mixed.tmj");
    fs::write(
        &map_path,
        r#"{
            "version": "1.10",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 3,
            "height": 1,
            "tilewidth": 8,
            "tileheight": 8,
            "tilesets": [
                {
                    "firstgid": 1,
                    "name": "Embedded",
                    "tilewidth": 8,
                    "tileheight": 8,
                    "tilecount": 4,
                    "columns": 2,
                    "image": "embedded.png",
                    "imagewidth": 16,
                    "imageheight": 16
                },
                {"firstgid": 5, "source": "external.tsj"}
            ],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 3,
                "height": 1,
                "encoding": "csv", "data": [1, 5, 8]
            }]
        }"#,
    )
    .expect("write mixed map");

    let ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect("import mixed map");
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.image.texture")
            .count(),
        2
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.tilemap.tileset")
            .count(),
        2
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.tilemap.tiledata")
            .count(),
        2
    );
    for fragment in ["tileset/1.acaciadata", "tileset/5.acaciadata"] {
        assert_eq!(
            result
                .outputs
                .iter()
                .find(|output| output.subasset.as_deref() == Some(fragment))
                .unwrap_or_else(|| panic!("missing {fragment}"))
                .asset_id,
            ctx.subasset_id(fragment).unwrap()
        );
    }

    let node_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.node.nodeasset")
        .expect("Node output");
    let node = read_packed_node(Path::new(&node_output.output_path));
    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap2D")
        .expect("tilemap key")
        .descriptor_id()
        .to_string();
    assert_eq!(
        node.nodes
            .iter()
            .filter(|node| node.components.contains_key(&tilemap_key))
            .count(),
        2
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
