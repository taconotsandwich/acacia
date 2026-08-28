use super::*;

use super::support::{make_ctx, make_temp_dir, write_solid_png, TMJ_TWO_TILE_LAYERS};

// -----------------------------------------------------------------------
// Test 1: TMJ embedded tileset emits node with Tilemap per layer
// -----------------------------------------------------------------------

#[test]
fn tmj_embedded_tileset_emits_node_with_tilemap_per_layer() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, TMJ_TWO_TILE_LAYERS).expect("write tmj");

    let ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let node_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.node.nodeasset")
        .count();
    let texture_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.image.texture")
        .count();
    let tileset_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.tilemap.tileset")
        .count();
    let sprite_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.render2d.sprite")
        .count();
    let tiledata_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.tilemap.tiledata")
        .count();

    assert_eq!(node_count, 1, "expected 1 Node output");
    assert_eq!(texture_count, 1, "expected 1 Texture output");
    assert_eq!(tileset_count, 1, "expected 1 Tileset output");
    assert_eq!(
        sprite_count, 4,
        "expected 4 Sprite outputs (2x2 grid = 4 tiles)"
    );
    assert_eq!(
        tiledata_count, 2,
        "expected 2 TileData outputs (one per layer)"
    );

    // Decode the emitted packed Node and verify its structure.
    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.node.nodeasset")
        .unwrap();
    let node_bytes = fs::read(&node_output.output_path).expect("read node file");
    let node_file = acacia_node::binary::read_binary(&node_bytes).expect("decode packed Node");
    acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");

    // 1 root + 2 tile layer children = 3 nodes
    assert_eq!(
        node_file.nodes.len(),
        3,
        "expected 3 nodes (1 root + 2 tile layers)"
    );

    // Root has no parent.
    let root = &node_file.nodes[0];
    assert!(root.parent.is_none());
    assert!(root.transform_2d.is_some());

    // Tile layer children.
    let layer_nodes: Vec<_> = node_file.nodes.iter().skip(1).collect();
    assert_eq!(layer_nodes.len(), 2);
    assert_eq!(layer_nodes[0].name, "ground_ts1".into());
    assert_eq!(layer_nodes[1].name, "decor_ts1".into());

    // Each layer node has a Tilemap component.
    for (idx, node) in layer_nodes.iter().enumerate() {
        assert!(
            !node.components.is_empty(),
            "layer node should have components"
        );
        // The component key is the descriptor id for acacia.render2d.Tilemap.
        let tilemap_key = {
            let key = DescriptorKey::new("acacia.render2d.Tilemap2D").unwrap();
            key.descriptor_id().to_string()
        };
        let comp = node
            .components
            .get(&tilemap_key)
            .unwrap_or_else(|| panic!("expected Tilemap component on node '{}'", node.name));
        let fields = comp.get("fields").expect("fields table");

        // Verify SizeX and SizeY.
        let size_x_key = FieldId::from_component_field(
            &DescriptorKey::new("acacia.render2d.Tilemap2D").unwrap(),
            "SizeX",
        )
        .to_string();
        let size_y_key = FieldId::from_component_field(
            &DescriptorKey::new("acacia.render2d.Tilemap2D").unwrap(),
            "SizeY",
        )
        .to_string();
        assert_eq!(
            fields.get(&size_x_key).and_then(|v| v.as_integer()),
            Some(4)
        );
        assert_eq!(
            fields.get(&size_y_key).and_then(|v| v.as_integer()),
            Some(4)
        );

        // SortOrder should match layer index.
        let sort_order_key = FieldId::from_component_field(
            &DescriptorKey::new("acacia.render2d.Tilemap2D").unwrap(),
            "SortOrder",
        )
        .to_string();
        assert_eq!(
            fields.get(&sort_order_key).and_then(|v| v.as_integer()),
            Some(idx as i64),
            "SortOrder should match layer index"
        );
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
