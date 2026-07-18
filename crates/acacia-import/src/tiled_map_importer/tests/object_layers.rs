use super::*;

use super::support::{make_ctx, make_temp_dir, write_solid_png};

// -----------------------------------------------------------------------
// Test 2: TMX object layer emits collider nodes
// -----------------------------------------------------------------------

const TMX_WITH_OBJECT_LAYER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
// Test 9: Ellipse with sub-pixel rounding still becomes a circle collider
// -----------------------------------------------------------------------

#[test]
fn ellipse_with_subpixel_rounding_still_becomes_circle() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // width=32.0, height=31.9999999 — within ELLIPSE_CIRCULARITY_TOLERANCE.
    // Without the tolerance fix this ellipse would silently drop the collider.
    let map_json = r#"{
            "version": "1.10", "tiledversion": "1.10.0",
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
