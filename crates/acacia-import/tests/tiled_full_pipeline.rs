#![cfg(feature = "acacia-render2d")]

//! End-to-end pipeline test for the Tiled (`.tmj` / `.tmx`) importer.
//!
//! Per-commit tests already cover the parser, the importer's individual
//! emissions, and a `TileDataLoader` byte round-trip. This file goes one step
//! further: drive a Tiled map through the public
//! `ImporterRegistry::with_defaults() -> into_pipeline -> import_file` surface
//! that downstream callers (the editor, `acacia build`) actually use, then
//! parse the emitted `.node` cache file through `acacia_node::NodeFile` to
//! confirm the importer's output is loadable by the runtime's node-file path.

use std::fs;
use std::path::PathBuf;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
use acacia_node::NodeFile;
use image::RgbaImage;

const TMJ_MAP_WITH_OBJECTS: &str = r#"{
    "version": "1.10", "tiledversion": "1.10.0",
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
            "encoding": "csv", "data": [1,1,1,1, 1,0,0,1, 1,0,0,1, 1,1,1,1]
        },
        {
            "type": "objectgroup",
            "id": 2,
            "name": "collisions",
            "objects": [
                {
                    "id": 10,
                    "name": "wall",
                    "class": "",
                    "x": 8.0,
                    "y": 8.0,
                    "width": 16.0,
                    "height": 16.0,
                    "rotation": 0.0,
                    "visible": true
                },
                {
                    "id": 11,
                    "name": "ramp",
                    "class": "",
                    "x": 32.0,
                    "y": 32.0,
                    "width": 0.0,
                    "height": 0.0,
                    "rotation": 0.0,
                    "visible": true,
                    "polygon": [
                        {"x": 0.0, "y": 0.0},
                        {"x": 16.0, "y": 0.0},
                        {"x": 8.0, "y": 16.0}
                    ]
                }
            ]
        }
    ]
}"#;

fn unique_tmp(prefix: &str) -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("{prefix}-{id}"));
    fs::create_dir_all(&dir).expect("create tmpdir");
    dir
}

fn write_solid_png(path: &PathBuf, w: u32, h: u32, rgba: [u8; 4]) {
    let mut img = RgbaImage::new(w, h);
    for pixel in img.pixels_mut() {
        *pixel = image::Rgba(rgba);
    }
    img.save(path).expect("save png");
}

fn tilemap_field_key(name: &str) -> String {
    let key = DescriptorKey::new("acacia.render2d.Tilemap").expect("valid descriptor key");
    FieldId::from_component_field(&key, name).to_string()
}

fn tilemap_descriptor_id() -> String {
    DescriptorKey::new("acacia.render2d.Tilemap")
        .expect("valid descriptor key")
        .descriptor_id()
        .to_string()
}

fn collider_descriptor_id() -> String {
    DescriptorKey::new("acacia.physics2d.Collider2D")
        .expect("valid descriptor key")
        .descriptor_id()
        .to_string()
}

fn collider_field_key(name: &str) -> String {
    let key = DescriptorKey::new("acacia.physics2d.Collider2D").expect("valid descriptor key");
    FieldId::from_component_field(&key, name).to_string()
}

#[test]
fn tiled_map_round_trips_through_acacia_node_loader() {
    let asset_dir = unique_tmp("acacia-tiled-e2e-asset");
    let cache_dir = unique_tmp("acacia-tiled-e2e-cache");

    // Fixtures.
    write_solid_png(&asset_dir.join("terrain.png"), 32, 32, [80, 160, 80, 255]);
    let map_path = asset_dir.join("level.tmj");
    fs::write(&map_path, TMJ_MAP_WITH_OBJECTS).expect("write tmj fixture");

    // Drive the public surface: registry -> pipeline -> import_file.
    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    let asset_id = pipeline
        .import_file(&map_path)
        .expect("Tiled map import succeeds end-to-end");

    // The registry now knows about the .tmj asset.
    let registry_entry = pipeline
        .registry()
        .lookup(asset_id)
        .expect("registry entry for the imported tmj");
    assert_eq!(
        registry_entry.path, "assets/level.tmj",
        "registry should store the canonical project asset path"
    );

    // Locate the emitted .node cache file. The pipeline namespaces cache
    // outputs by the active platform profile (`desktop` by default), so the
    // primary `.node` lands at `<cache>/<profile>/<asset_id>.node`.
    let node_path = cache_dir.join("desktop").join(format!("{asset_id}.node"));
    assert!(
        node_path.exists(),
        ".node cache file should be on disk at {}",
        node_path.display()
    );

    // Parse and validate through the strict v1 path node loading and
    // node-instance expansion apply (`parse_node_file` plus
    // `resolve_typed_node_dimensions`, which requires the `dimension` key on
    // every node). A lenient `toml::from_str` here once masked emitted nodes
    // with no `dimension` key.
    let node_text = fs::read_to_string(&node_path).expect("read .node file");
    let node_file: NodeFile =
        acacia_node::parse_node_file(&node_text).expect("NodeFile parses emitted TOML");
    let dimensions = acacia_node::load::resolve_typed_node_dimensions(&node_file)
        .expect("emitted node file passes strict v1 dimension validation");
    assert!(
        node_file
            .nodes
            .iter()
            .all(|node| dimensions[&node.id] == acacia_node::NodeDimension::D2),
        "every node the tiled map importer produces is 2D content"
    );

    assert_eq!(
        node_file.header.format_version, 1,
        "node file format version should be 1"
    );

    // Layout: 1 root + 1 tile-layer child + 2 object children (rect + polygon).
    assert_eq!(
        node_file.nodes.len(),
        4,
        "expected 4 nodes (1 root + 1 tile layer + 2 objects)"
    );

    let root = &node_file.nodes[0];
    assert!(root.parent.is_none(), "root has no parent");
    assert!(root.transform_2d.is_some(), "root carries a 2D transform");

    let root_id = root.id;
    for child in node_file.nodes.iter().skip(1) {
        assert_eq!(
            child.parent,
            Some(root_id),
            "every non-root node should parent to the root, got: {:?}",
            child.parent
        );
        assert!(
            child.transform_2d.is_some(),
            "every child node should carry a 2D transform"
        );
    }

    // Tile-layer child carries the Tilemap component with valid handles.
    let tile_layer = &node_file.nodes[1];
    assert_eq!(tile_layer.name, "ground_ts1");
    let tilemap_payload = tile_layer
        .components
        .get(&tilemap_descriptor_id())
        .expect("ground layer carries Tilemap component");
    let tilemap_fields = tilemap_payload
        .get("fields")
        .and_then(|v| v.as_table())
        .expect("Tilemap component encodes its fields under [fields]");

    let size_x = tilemap_fields
        .get(&tilemap_field_key("SizeX"))
        .and_then(|v| v.as_integer())
        .expect("SizeX field present");
    let size_y = tilemap_fields
        .get(&tilemap_field_key("SizeY"))
        .and_then(|v| v.as_integer())
        .expect("SizeY field present");
    assert_eq!((size_x, size_y), (4, 4));

    let tileset_id_str = tilemap_fields
        .get(&tilemap_field_key("Tileset"))
        .and_then(|v| v.as_str())
        .expect("Tileset field is a string asset id");
    let tileset_id: AssetId = tileset_id_str
        .parse()
        .expect("Tileset asset id parses as UUID");
    assert_ne!(
        tileset_id,
        AssetId::NIL,
        "embedded tileset should produce a real (non-NIL) tileset id"
    );

    let tile_data_id_str = tilemap_fields
        .get(&tilemap_field_key("TileData"))
        .and_then(|v| v.as_str())
        .expect("TileData field is a string asset id");
    let tile_data_id: AssetId = tile_data_id_str
        .parse()
        .expect("TileData asset id parses as UUID");
    assert_ne!(
        tile_data_id,
        AssetId::NIL,
        "tile-layer should reference a real TileData asset"
    );

    // The .bin tile-data cache file should exist on disk under the same
    // profile-namespaced directory so the runtime loader can read it.
    let tile_data_path = cache_dir
        .join("desktop")
        .join(format!("{tile_data_id}.bin"));
    assert!(
        tile_data_path.exists(),
        "tile data .bin should exist at {}",
        tile_data_path.display()
    );

    // Object-layer children: rectangle becomes Collider2D box; polygon
    // becomes Collider2D polygon.
    let rect_node = &node_file.nodes[2];
    let poly_node = &node_file.nodes[3];

    let rect_collider = rect_node
        .components
        .get(&collider_descriptor_id())
        .expect("rect object carries Collider2D");
    let rect_fields = rect_collider
        .get("fields")
        .and_then(|v| v.as_table())
        .expect("Collider2D fields table");
    let rect_shape = rect_fields
        .get(&collider_field_key("shape"))
        .and_then(|v| v.as_str())
        .expect("Collider2D shape field");
    assert_eq!(rect_shape, "box");

    let poly_collider = poly_node
        .components
        .get(&collider_descriptor_id())
        .expect("polygon object carries Collider2D");
    let poly_fields = poly_collider
        .get("fields")
        .and_then(|v| v.as_table())
        .expect("Collider2D fields table");
    let poly_shape = poly_fields
        .get(&collider_field_key("shape"))
        .and_then(|v| v.as_str())
        .expect("Collider2D shape field");
    assert_eq!(poly_shape, "polygon");

    // Tear down.
    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
