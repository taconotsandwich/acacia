use super::*;
use acacia_asset::{ImportContext, PlatformProfile};
use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_node::file::NodeFile;
use acacia_tilemap::tile_data::TileDataLoader;
use image::ImageEncoder;
use std::fs;
use std::path::PathBuf;

fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-tiled-test-{id}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_solid_png(path: &std::path::Path, w: u32, h: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

fn make_ctx(source: &std::path::Path, cache_dir: &std::path::Path) -> ImportContext {
    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();
    ctx
}

// -----------------------------------------------------------------------
// Test 1: TMJ embedded tileset emits node with Tilemap per layer
// -----------------------------------------------------------------------

const TMJ_TWO_TILE_LAYERS: &str = r#"{
        "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4,
        "height": 4,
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
            "imageheight": 32,
            "tiles": []
        }],
        "layers": [
            {
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 4,
                "height": 4,
                "data": [1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1]
            },
            {
                "type": "tilelayer",
                "id": 2,
                "name": "decor",
                "width": 4,
                "height": 4,
                "data": [0,0,0,0,0,2,2,0,0,2,2,0,0,0,0,0]
            }
        ]
    }"#;

#[test]
fn tmj_embedded_tileset_emits_node_with_tilemap_per_layer() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, TMJ_TWO_TILE_LAYERS).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let node_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Node")
        .count();
    let texture_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Texture")
        .count();
    let tileset_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Tileset")
        .count();
    let sprite_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Sprite")
        .count();
    let tiledata_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "TileData")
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

    // Parse the emitted .node file and verify structure.
    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Node")
        .unwrap();
    let node_bytes = fs::read(&node_output.output_path).expect("read node file");
    let node_text = String::from_utf8(node_bytes).expect("utf8");
    let node_file: NodeFile = acacia_node::parse_node_file(&node_text).expect("parse node toml");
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
    assert_eq!(layer_nodes[0].name, "ground");
    assert_eq!(layer_nodes[1].name, "decor");

    // Each layer node has a Tilemap component.
    for (idx, node) in layer_nodes.iter().enumerate() {
        assert!(
            !node.components.is_empty(),
            "layer node should have components"
        );
        // The component key is the descriptor id for acacia.render2d.Tilemap.
        let tilemap_key = {
            let key = DescriptorKey::new("acacia.render2d.Tilemap").unwrap();
            key.descriptor_id().to_string()
        };
        let comp = node
            .components
            .get(&tilemap_key)
            .unwrap_or_else(|| panic!("expected Tilemap component on node '{}'", node.name));
        let fields = comp.get("fields").expect("fields table");

        // Verify SizeX and SizeY.
        let size_x_key = FieldId::from_component_field(
            &DescriptorKey::new("acacia.render2d.Tilemap").unwrap(),
            "SizeX",
        )
        .to_string();
        let size_y_key = FieldId::from_component_field(
            &DescriptorKey::new("acacia.render2d.Tilemap").unwrap(),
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
            &DescriptorKey::new("acacia.render2d.Tilemap").unwrap(),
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

// -----------------------------------------------------------------------
// Test 2: TMX object layer emits collider nodes
// -----------------------------------------------------------------------

const TMX_WITH_OBJECT_LAYER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16" tilecount="4" columns="2">
        <image source="terrain.png" width="32" height="32"/>
    </tileset>
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="csv">1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1</data>
    </layer>
    <objectgroup id="2" name="Objects">
        <object id="1" name="wall" x="0" y="0" width="32" height="16"/>
        <object id="2" name="barrier" x="64" y="0">
            <polygon points="0,0 20,0 10,20"/>
        </object>
        <object id="3" name="spawn" x="80" y="80">
            <point/>
        </object>
    </objectgroup>
</map>"#;

#[test]
fn tmx_object_layer_emits_collider_nodes() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);
    let map_path = dir.join("level.tmx");
    fs::write(&map_path, TMX_WITH_OBJECT_LAYER).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Node")
        .unwrap();
    let node_text = String::from_utf8(fs::read(&node_output.output_path).unwrap()).unwrap();
    let node_file: NodeFile = acacia_node::parse_node_file(&node_text).expect("parse node toml");
    acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");

    // 1 root + 1 tile layer + 3 object nodes = 5
    assert_eq!(node_file.nodes.len(), 5, "expected 5 nodes");

    // Find the object nodes by name.
    let wall_node = node_file
        .nodes
        .iter()
        .find(|n| n.name == "wall")
        .expect("wall node");
    let barrier_node = node_file
        .nodes
        .iter()
        .find(|n| n.name == "barrier")
        .expect("barrier node");
    let spawn_node = node_file
        .nodes
        .iter()
        .find(|n| n.name == "spawn")
        .expect("spawn node");

    // Wall: box collider.
    let collider_key = DescriptorKey::new("acacia.physics2d.Collider2D")
        .unwrap()
        .descriptor_id()
        .to_string();
    assert!(
        wall_node.components.contains_key(&collider_key),
        "wall should have Collider2D"
    );
    let shape_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.physics2d.Collider2D").unwrap(),
        "shape",
    )
    .to_string();
    let wall_fields = wall_node
        .components
        .get(&collider_key)
        .unwrap()
        .get("fields")
        .unwrap();
    assert_eq!(
        wall_fields.get(&shape_field).and_then(|v| v.as_str()),
        Some("box"),
        "wall should have box shape"
    );

    // Barrier: polygon collider.
    assert!(
        barrier_node.components.contains_key(&collider_key),
        "barrier should have Collider2D"
    );
    let barrier_fields = barrier_node
        .components
        .get(&collider_key)
        .unwrap()
        .get("fields")
        .unwrap();
    assert_eq!(
        barrier_fields.get(&shape_field).and_then(|v| v.as_str()),
        Some("polygon"),
        "barrier should have polygon shape"
    );
    let verts_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.physics2d.Collider2D").unwrap(),
        "vertices",
    )
    .to_string();
    let verts = barrier_fields
        .get(&verts_field)
        .and_then(|v| v.as_array())
        .unwrap();
    assert_eq!(verts.len(), 3, "polygon should have 3 vertices");

    // Spawn: no collider.
    assert!(
        !spawn_node.components.contains_key(&collider_key),
        "spawn (point) should have no Collider2D"
    );
    // But it should have a transform_2d at the right position.
    let t2d = spawn_node.transform_2d.as_ref().expect("transform_2d");
    assert!(
        (t2d.position[0] - 80.0).abs() < 0.01,
        "spawn x should be 80"
    );
    assert!(
        (t2d.position[1] - 80.0).abs() < 0.01,
        "spawn y should be 80"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 3: Tile layer data round-trips through TileDataLoader
// -----------------------------------------------------------------------

#[test]
fn tile_layer_data_round_trips_through_tile_data_loader() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, TMJ_TWO_TILE_LAYERS).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    // Find the TileData output for the first tile layer (ground).
    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData" && o.subasset.as_deref() == Some("tiledata/1"))
        .expect("tiledata/1 output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // ground layer: [1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1]
    // GID 1 -> local 0 (first_gid=1, so local = gid - 1 = 0)
    // GID 0 -> None
    let expected: Vec<Option<u16>> = vec![
        Some(0),
        Some(0),
        Some(0),
        Some(0),
        Some(0),
        None,
        None,
        Some(0),
        Some(0),
        None,
        None,
        Some(0),
        Some(0),
        Some(0),
        Some(0),
        Some(0),
    ];
    assert_eq!(
        tile_data.tiles, expected,
        "decoded TileData should match expected tiles"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 3b: Tile layer rows are reversed on import (Tiled is +Y down,
// the engine renders Y-up). Uses vertically asymmetric data so the
// reversal is actually observable.
// -----------------------------------------------------------------------

#[test]
fn tile_layer_rows_are_reversed_for_y_up_rendering() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    // 2x3 layer, row-major top-down:
    //   row 0 (top):    [gid 1, gid 0]
    //   row 1 (middle): [gid 0, gid 2]
    //   row 2 (bottom): [gid 3, gid 3]
    // firstgid = 1 so gid g -> local (g - 1); gid 0 -> None.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 3,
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
                "imageheight": 32,
                "tiles": []
            }],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 3,
                "data": [1, 0, 0, 2, 3, 3]
            }]
        }"#;

    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // Rows reversed bottom-to-top so Tiled's top row renders at the top
    // of the Y-up world:
    //   stored row 0 = Tiled bottom [gid 3, gid 3] -> [Some(2), Some(2)]
    //   stored row 1 = Tiled middle [gid 0, gid 2] -> [None, Some(1)]
    //   stored row 2 = Tiled top    [gid 1, gid 0] -> [Some(0), None]
    assert_eq!(
        tile_data.tiles,
        vec![Some(2), Some(2), None, Some(1), Some(0), None],
        "import must reverse layer rows for Y-up rendering"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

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

// -----------------------------------------------------------------------
// Test 5: Flip bits in GID are masked off
// -----------------------------------------------------------------------

#[test]
fn flip_bits_in_gid_are_masked_off() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    // GID 1 with horizontal flip bit set = 0x80000001.
    // After masking: actual gid = 1, local id = 0.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 1,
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
                "imageheight": 32,
                "tiles": []
            }],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 1,
                "data": [2147483649, 1]
            }]
        }"#;
    // 2147483649 = 0x80000001

    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // Both GIDs map to local id 0 (gid 1 -> local 0, flipped gid 1 -> local 0).
    assert_eq!(
        tile_data.tiles,
        vec![Some(0), Some(0)],
        "flip bits should be masked off, both tiles should be local id 0"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 6: Unknown GID outside first tileset range warns and skips
// -----------------------------------------------------------------------

#[test]
fn unknown_gid_outside_first_tileset_range_warns_and_skips() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    // Tileset has tilecount=4, firstgid=1, so valid range is [1, 4].
    // GID 99 is out of range.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 1,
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
                "imageheight": 32,
                "tiles": []
            }],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 1,
                "data": [1, 99]
            }]
        }"#;

    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // GID 1 -> local 0; GID 99 -> None (out of range).
    assert_eq!(
        tile_data.tiles,
        vec![Some(0), None],
        "out-of-range GID should decode to None"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 7: No-op reimport is silent when nothing changed
// -----------------------------------------------------------------------

#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, TMJ_TWO_TILE_LAYERS).expect("write tmj");

    let asset_id = AssetId::new();
    let make_ctx_fn = || {
        let mut c = ImportContext::new(
            asset_id,
            map_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );
        c.active_profile = PlatformProfile::default();
        c
    };

    let mut ctx1 = make_ctx_fn();
    let result1 = TiledMapImporter.import(&mut ctx1).expect("first import");

    let mut ctx2 = make_ctx_fn();
    let result2 = TiledMapImporter.import(&mut ctx2).expect("second import");

    assert_eq!(
        result1.output_hash, result2.output_hash,
        "reimport of identical content should produce the same hash"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 8: Infinite map returns error
// -----------------------------------------------------------------------

#[test]
fn infinite_map_returns_error() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4,
            "height": 4,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": true,
            "tilesets": [],
            "layers": []
        }"#;
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let err = TiledMapImporter
        .import(&mut ctx)
        .err()
        .expect("infinite map should fail");

    match err {
        AssetRegistryError::Import(msg) => {
            assert!(
                msg.contains("infinite"),
                "error should mention 'infinite', got: {msg}"
            );
        }
        other => panic!("unexpected error kind: {other:?}"),
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 9: Ellipse with sub-pixel rounding still becomes a circle collider
// -----------------------------------------------------------------------

#[test]
fn ellipse_with_subpixel_rounding_still_becomes_circle() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // width=32.0, height=31.9999999 — within ELLIPSE_CIRCULARITY_TOLERANCE.
    // Without the tolerance fix this ellipse would silently drop the collider.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4,
            "height": 4,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [],
            "layers": [{
                "type": "objectgroup",
                "id": 1,
                "name": "Objects",
                "objects": [{
                    "id": 1,
                    "name": "coin",
                    "x": 0.0,
                    "y": 0.0,
                    "width": 32.0,
                    "height": 31.9999999,
                    "ellipse": true
                }]
            }]
        }"#;
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Node")
        .unwrap();
    let node_text = String::from_utf8(fs::read(&node_output.output_path).unwrap()).unwrap();
    let node_file: NodeFile = acacia_node::parse_node_file(&node_text).expect("parse node toml");
    acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");

    let coin_node = node_file
        .nodes
        .iter()
        .find(|n| n.name == "coin")
        .expect("coin node");

    let collider_key = DescriptorKey::new("acacia.physics2d.Collider2D")
        .unwrap()
        .descriptor_id()
        .to_string();
    assert!(
        coin_node.components.contains_key(&collider_key),
        "near-circular ellipse should emit a Collider2D"
    );

    let fields = coin_node
        .components
        .get(&collider_key)
        .unwrap()
        .get("fields")
        .unwrap();

    let shape_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.physics2d.Collider2D").unwrap(),
        "shape",
    )
    .to_string();
    assert_eq!(
        fields.get(&shape_field).and_then(|v| v.as_str()),
        Some("circle"),
        "near-circular ellipse should produce a circle shape"
    );

    let radius_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.physics2d.Collider2D").unwrap(),
        "radius",
    )
    .to_string();
    let radius = fields
        .get(&radius_field)
        .and_then(|v| v.as_float())
        .expect("radius field should exist");
    assert!(
        (radius - 16.0).abs() < 0.01,
        "radius should be close to 16.0, got {radius}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 10: Infinite TMX map returns error (exercises the XML path)
// -----------------------------------------------------------------------

#[test]
fn infinite_map_returns_error_tmx() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let map_tmx = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="1">
</map>"#;
    let map_path = dir.join("level.tmx");
    fs::write(&map_path, map_tmx).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let err = TiledMapImporter
        .import(&mut ctx)
        .err()
        .expect("infinite TMX map should fail");

    match err {
        AssetRegistryError::Import(msg) => {
            assert!(
                msg.contains("infinite"),
                "error should mention 'infinite', got: {msg}"
            );
        }
        other => panic!("unexpected error kind: {other:?}"),
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// -----------------------------------------------------------------------
// Test 11: TMX layers without id= produce distinct tiledata subassets
// -----------------------------------------------------------------------

#[test]
fn tmx_layers_without_id_emit_distinct_tiledata_subassets() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    let map_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16" tilecount="4" columns="2">
        <image source="terrain.png" width="32" height="32"/>
    </tileset>
    <layer name="Alpha" width="2" height="2">
        <data encoding="csv">1,0,0,1</data>
    </layer>
    <layer name="Beta" width="2" height="2">
        <data encoding="csv">0,1,1,0</data>
    </layer>
    <layer name="Gamma" width="2" height="2">
        <data encoding="csv">1,1,0,0</data>
    </layer>
</map>"#;

    let map_path = dir.join("level.tmx");
    fs::write(&map_path, map_xml).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let tiledata_outputs: Vec<_> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "TileData")
        .collect();

    assert_eq!(tiledata_outputs.len(), 3, "expected 3 TileData outputs");

    let subasset_keys: Vec<_> = tiledata_outputs
        .iter()
        .filter_map(|o| o.subasset.as_deref())
        .collect();
    let unique_keys: std::collections::HashSet<_> = subasset_keys.iter().collect();
    assert_eq!(
        unique_keys.len(),
        3,
        "all three TileData subassets must have distinct keys, got: {subasset_keys:?}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 12: Tileset without tilecount derives it from image dimensions
// -----------------------------------------------------------------------

#[test]
fn tileset_without_tilecount_derives_from_image_dimensions() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // 32x32 image, 16x16 tiles: 2 columns, 2 rows = 4 tiles.
    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    let map_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="1" height="1" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16">
        <image source="terrain.png" width="32" height="32"/>
    </tileset>
    <layer id="1" name="Ground" width="1" height="1">
        <data encoding="csv">1</data>
    </layer>
</map>"#;

    let map_path = dir.join("level.tmx");
    fs::write(&map_path, map_xml).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = acacia_loader::loader::LoadContext::new(acacia_core::AssetId::new());
    let tile_data = acacia_tilemap::tile_data::TileDataLoader
        .load(&bytes, &mut lctx)
        .expect("load tile data");

    // GID 1 with first_gid=1 -> local id 0 (in range 0..4 tiles).
    assert_eq!(
        tile_data.tiles,
        vec![Some(0)],
        "GID 1 should map to local id 0 when tile_count derived from image"
    );

    let sprite_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Sprite")
        .count();
    assert_eq!(sprite_count, 4, "32x32 / 16x16 = 4 tiles -> 4 sprites");

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// Test 13: Multi-tileset GID dispatch — one tile layer with GIDs that
// span two embedded tilesets emits one TileData + one Tilemap child node
// per tileset that contributed at least one cell.
// -----------------------------------------------------------------------

const TMJ_TWO_TILESETS_ONE_LAYER: &str = r#"{
        "tiledversion": "1.10.0",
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
                "data": [1, 5, 0, 8]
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

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    // Two TileData outputs: one for each tileset that contributed.
    let tiledata_outputs: Vec<&ImportOutput> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "TileData")
        .collect();
    assert_eq!(
        tiledata_outputs.len(),
        2,
        "expected 2 TileData outputs (one per tileset slice)"
    );

    // Subasset keys: the first tileset stays at `tiledata/{layer_id}`,
    // additional tilesets use `tiledata/{layer_id}/{first_gid}`.
    let ts_a_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData" && o.subasset.as_deref() == Some("tiledata/1"))
        .expect("tiledata/1 (first tileset) output");
    let ts_b_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData" && o.subasset.as_deref() == Some("tiledata/1/5"))
        .expect("tiledata/1/5 (second tileset) output");

    // Decode both blobs through the production loader.
    let ts_a_bytes = fs::read(&ts_a_output.output_path).expect("read ts_a bin");
    let mut lctx_a = LoadContext::new(AssetId::new());
    let ts_a_data = TileDataLoader
        .load(&ts_a_bytes, &mut lctx_a)
        .expect("load ts_a");
    // Layer data: [1, 5, 0, 8]
    //  - GID 1 -> local 0 in tileset A (first_gid=1)
    //  - GID 5 -> belongs to tileset B → None in A's slice
    //  - GID 0 -> empty
    //  - GID 8 -> belongs to tileset B → None in A's slice
    assert_eq!(
        ts_a_data.tiles,
        vec![Some(0), None, None, None],
        "tileset A slice should carry only the GID=1 cell"
    );

    let ts_b_bytes = fs::read(&ts_b_output.output_path).expect("read ts_b bin");
    let mut lctx_b = LoadContext::new(AssetId::new());
    let ts_b_data = TileDataLoader
        .load(&ts_b_bytes, &mut lctx_b)
        .expect("load ts_b");
    // Layer data: [1, 5, 0, 8]
    //  - GID 1 -> belongs to tileset A → None in B's slice
    //  - GID 5 -> local 0 in tileset B (first_gid=5)
    //  - GID 0 -> empty
    //  - GID 8 -> local 3 in tileset B
    assert_eq!(
        ts_b_data.tiles,
        vec![None, Some(0), None, Some(3)],
        "tileset B slice should carry the GID=5 and GID=8 cells"
    );

    // The .node file should contain two child Tilemap nodes for the same
    // source layer, each referencing the right Tileset + TileData handle.
    let node_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Node")
        .expect("Node output");
    let node_text = String::from_utf8(fs::read(&node_output.output_path).unwrap()).unwrap();
    let node_file: NodeFile = acacia_node::parse_node_file(&node_text).expect("parse node toml");
    acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");

    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap")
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

    // The first child keeps the raw layer name; the additional child
    // gets the `_ts{first_gid}` suffix.
    let ground_node = tilemap_nodes
        .iter()
        .find(|n| n.name == "ground")
        .expect("primary 'ground' child node");
    let ground_ts5_node = tilemap_nodes
        .iter()
        .find(|n| n.name == "ground_ts5")
        .expect("'ground_ts5' child node");

    // Both children parent to the root.
    let root_id = node_file.nodes[0].id;
    assert_eq!(ground_node.parent, Some(root_id));
    assert_eq!(ground_ts5_node.parent, Some(root_id));

    // Their Tilemap components should point at distinct tileset + tile
    // data asset ids, matching the per-tileset subasset outputs.
    let tileset_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.render2d.Tilemap").unwrap(),
        "Tileset",
    )
    .to_string();
    let tile_data_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.render2d.Tilemap").unwrap(),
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
