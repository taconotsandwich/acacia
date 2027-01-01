use super::*;
use acacia_core::Vector2;

use acacia_tilemap::loader::Tileset2DLoader;
use acacia_tilemap::tileset::TileCollision2D;

use super::support::{make_ctx, make_temp_dir, write_solid_png};

#[test]
fn external_only_tmj_resolves_nested_tsj_assets_and_tile_metadata() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let map_dir = dir.join("maps");
    let metadata_dir = dir.join("tilesets").join("world");
    let image_dir = dir.join("images");
    fs::create_dir_all(&map_dir).expect("create map directory");
    fs::create_dir_all(&metadata_dir).expect("create metadata directory");
    fs::create_dir_all(&image_dir).expect("create image directory");

    write_solid_png(&image_dir.join("terrain.png"), 20, 20, [100, 150, 200, 255]);
    let metadata_path = metadata_dir.join("terrain.tsj");
    fs::write(
        &metadata_path,
        r#"{
            "version": "1.10",
            "name": "Terrain",
            "tilewidth": 8,
            "tileheight": 8,
            "spacing": 2,
            "margin": 1,
            "image": "../../images/terrain.png",
            "tiles": [{
                "id": 0,
                "properties": [
                    {"name": "walkable", "type": "bool", "value": false}
                ],
                "objectgroup": {"objects": [
                    {"id": 1, "x": 0, "y": 0, "width": 8, "height": 8}
                ]}
            }]
        }"#,
    )
    .expect("write TSJ");

    let map_path = map_dir.join("level.tmj");
    fs::write(
        &map_path,
        r#"{
            "version": "1.10", "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 2,
            "tilewidth": 8,
            "tileheight": 8,
            "infinite": false,
            "tilesets": [{"firstgid": 1, "source": "../tilesets/world/terrain.tsj"}],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 2,
                "encoding": "csv", "data": [1, 2, 3, 4]
            }]
        }"#,
    )
    .expect("write TMJ");

    let expected_metadata = map_dir.join("../tilesets/world/terrain.tsj");
    let expected_image = map_dir.join("../tilesets/world/../../images/terrain.png");
    let mut expected_inputs = vec![expected_metadata.clone(), expected_image.clone()];
    expected_inputs.sort();
    let analysis = TiledMapImporter
        .analyze(&acacia_import_test_support::requests::analyze_request(
            map_path.to_string_lossy(),
            dir.to_string_lossy(),
        ))
        .expect("analyze Tiled map");
    assert_eq!(analysis.source_inputs(), expected_inputs.as_slice());

    let ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect("import external-only TMJ");

    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.image.texture")
            .count(),
        1
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.render2d.sprite")
            .count(),
        4
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.tilemap.tiledata")
            .count(),
        1
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .find(|output| { output.subasset.as_deref() == Some("texture/1.acaciadata") })
            .expect("texture/1.acaciadata")
            .asset_id,
        ctx.subasset_id("texture/1.acaciadata").unwrap()
    );
    let tileset_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.tilemap.tileset")
        .expect("tileset output");

    let bytes = fs::read(&tileset_output.output_path).expect("read emitted tileset");
    let mut load_ctx = LoadContext::new(ctx.asset_id());
    let tileset = Tileset2DLoader
        .load(&bytes, &mut load_ctx)
        .expect("load emitted tileset");
    assert_eq!(acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset).len(), 4);
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)[0]
            .sprite_rect
            .min(),
        Vector2::new(1.0, 1.0)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)[1]
            .sprite_rect
            .min(),
        Vector2::new(11.0, 1.0)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)[0].collision,
        Some(TileCollision2D::Full)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)[0]
            .properties
            .get("walkable"),
        Some(&acacia_binary::Value::Boolean(false))
    );

    let node_file = emitted_node(&result);
    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap2D")
        .expect("tilemap key")
        .descriptor_id()
        .to_string();
    let tilemap_node = node_file
        .nodes
        .iter()
        .find(|node| node.components.contains_key(&tilemap_key))
        .expect("external-only map should emit a Tilemap node");
    let tileset_field = FieldId::from_component_field(
        &DescriptorKey::new("acacia.render2d.Tilemap2D").expect("tilemap key"),
        "Tileset",
    )
    .to_string();
    let fields = tilemap_node
        .components
        .get(&tilemap_key)
        .and_then(|component| component.get("fields"))
        .and_then(acacia_binary::Value::as_table)
        .expect("tilemap fields");
    assert_eq!(
        fields.get(&tileset_field).and_then(acacia_binary::Value::as_str),
        Some(tileset_output.asset_id.to_string().as_str())
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn external_only_tmx_resolves_tsx_and_emits_usable_tilemap() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let map_dir = dir.join("maps");
    let metadata_dir = dir.join("tilesets");
    let image_dir = metadata_dir.join("art");
    fs::create_dir_all(&map_dir).expect("create map directory");
    fs::create_dir_all(&image_dir).expect("create image directory");

    write_solid_png(&image_dir.join("dungeon.png"), 16, 8, [80, 60, 40, 255]);
    fs::write(
        metadata_dir.join("dungeon.tsx"),
        r#"<tileset version="1.10" name="Dungeon" tilewidth="8" tileheight="8" tilecount="2" columns="2">
            <image source="art/dungeon.png"/>
        </tileset>"#,
    )
    .expect("write TSX");
    let map_path = map_dir.join("level.tmx");
    fs::write(
        &map_path,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="2" height="1" tilewidth="8" tileheight="8" infinite="0">
  <tileset firstgid="1" source="../tilesets/dungeon.tsx"/>
  <layer id="1" name="ground" width="2" height="1">
    <data encoding="csv">1,2</data>
  </layer>
</map>"#,
    )
    .expect("write TMX");

    let ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect("import external-only TMX");
    assert!(
        result
            .outputs
            .iter()
            .any(|output| output.type_name == "acacia.tilemap.tileset")
    );
    assert!(
        result
            .outputs
            .iter()
            .any(|output| output.type_name == "acacia.tilemap.tiledata")
    );
    let node = emitted_node(&result);
    let tilemap_key = DescriptorKey::new("acacia.render2d.Tilemap2D")
        .expect("tilemap key")
        .descriptor_id()
        .to_string();
    assert!(node.nodes.iter().any(|node| node.components.contains_key(&tilemap_key)));

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn malformed_external_tileset_reports_metadata_path() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    fs::write(dir.join("broken.tsj"), r#"{"name":"Broken","#).expect("write malformed TSJ");
    let map_path = dir.join("level.tmj");
    fs::write(
        &map_path,
        r#"{
            "version": "1.10",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 1,
            "height": 1,
            "tilewidth": 8,
            "tileheight": 8,
            "tilesets": [{"firstgid": 1, "source": "broken.tsj"}],
            "layers": [{"type": "tilelayer", "id": 1, "name": "ground",
                        "width": 1, "height": 1, "encoding": "csv", "data": [1]}]
        }"#,
    )
    .expect("write map");

    let ctx = make_ctx(&map_path, &cache_dir);
    let error = TiledMapImporter
        .execute(&ctx, &mut ())
        .expect_err("malformed external metadata should fail");
    let message = error.to_string();
    assert!(message.contains("failed to parse external Tiled tileset"));
    assert!(message.contains("broken.tsj"));

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

fn emitted_node(result: &ImportResult) -> NodeFile {
    let output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.node.nodeasset")
        .expect("Node output");
    let node = read_packed_node(Path::new(&output.output_path));
    acacia_node::load::validation::resolve_typed_node_dimensions(&node)
        .expect("Node output passes strict dimension validation");
    node
}
