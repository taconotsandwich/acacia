use super::*;
use acacia_tilemap::tileset::{TileCollision2D, TileNavigation2D, TileNavigationShape2D};

fn import_navigation(descriptor: &str, metadata: Option<(&str, &str)>) -> acacia_tilemap::Tileset2D {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    write_solid_png(&dir.join("terrain.png"), 64, 16, [80, 120, 160, 255]);
    if let Some((name, contents)) = metadata {
        fs::write(dir.join(name), contents).expect("write Tiled fixture");
    }
    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(&descriptor_path, descriptor).expect("write descriptor");
    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TilesetImporter.execute(&ctx, &mut ()).expect("import navigation");
    let output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.tilemap.tileset")
        .expect("tileset output");
    let bytes = fs::read(&output.output_path).expect("read emitted tileset");
    let runtime = Tileset2DLoader
        .load(&bytes, &mut LoadContext::new(asset_id))
        .expect("load tileset");
    fs::remove_dir_all(&dir).expect("remove fixture");
    fs::remove_dir_all(&cache_dir).expect("remove cache");
    runtime
}

#[test]
fn tiled_json_navigation_objects_keep_collision_and_apply_offsets_and_rotation() {
    let metadata = r#"{
        "version":"1.10", "name":"Terrain", "tilewidth":16, "tileheight":16,
        "tilecount":4, "columns":4, "image":"terrain.png",
        "tiles":[
            {"id":0,"objectgroup":{"objects":[
                {"id":1,"class":"navigation","x":8,"y":1,"rotation":90,
                 "polygon":[{"x":0,"y":0},{"x":4,"y":0},{"x":0,"y":4}]},
                {"id":2,"x":0,"y":0,"width":16,"height":16},
                {"id":3,"class":"navigation","x":1,"y":2,"width":3,"height":4}
            ]}},
            {"id":1,"objectgroup":{"objects":[
                {"id":4,"class":"navigation","x":0,"y":0,"width":16,"height":16}
            ]}},
            {"id":2,"objectgroup":{"objects":[
                {"id":5,"class":"navigation","x":0,"y":0,"point":true}
            ]}}
        ]
    }"#;
    let runtime = import_navigation(
        "[tileset]\nmode = \"tiled_json\"\nsource = \"terrain.tsj\"\n",
        Some(("terrain.tsj", metadata)),
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].collision,
        Some(TileCollision2D::Full)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].navigation,
        Some(TileNavigation2D {
            area: 0,
            shape: TileNavigationShape2D::Polygons(vec![
                vec![Vec2::new(8.0, 1.0), Vec2::new(8.0, 5.0), Vec2::new(4.0, 1.0)],
                vec![
                    Vec2::new(1.0, 2.0),
                    Vec2::new(4.0, 2.0),
                    Vec2::new(4.0, 6.0),
                    Vec2::new(1.0, 6.0)
                ],
            ]),
        })
    );
    assert!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[1]
            .collision
            .is_none()
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[1].navigation,
        Some(TileNavigation2D {
            area: 0,
            shape: TileNavigationShape2D::Polygons(vec![vec![
                Vec2::ZERO,
                Vec2::new(16.0, 0.0),
                Vec2::splat(16.0),
                Vec2::new(0.0, 16.0)
            ]]),
        })
    );
    assert!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[2]
            .collision
            .is_none()
    );
    assert!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[2]
            .navigation
            .is_none()
    );
    assert!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[3]
            .navigation
            .is_none()
    );
}

#[test]
fn tiled_xml_navigation_class_is_separate_from_collision() {
    let metadata = r#"<tileset version="1.10" name="Terrain" tilewidth="16" tileheight="16" tilecount="4" columns="4">
        <image source="terrain.png" width="64" height="16"/>
        <tile id="0"><objectgroup>
            <object id="1" class="navigation" x="2" y="3"><polygon points="0,0 8,0 0,8"/></object>
            <object id="2" x="0" y="0" width="16" height="16"/>
        </objectgroup></tile>
    </tileset>"#;
    let runtime = import_navigation(
        "[tileset]\nmode = \"tiled_json\"\nsource = \"terrain.tsx\"\n",
        Some(("terrain.tsx", metadata)),
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].collision,
        Some(TileCollision2D::Full)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].navigation,
        Some(TileNavigation2D {
            area: 0,
            shape: TileNavigationShape2D::Polygons(vec![vec![
                Vec2::new(2.0, 3.0),
                Vec2::new(10.0, 3.0),
                Vec2::new(2.0, 11.0)
            ]]),
        })
    );
}

#[test]
fn navigation_overrides_survive_grid_and_explicit_import_and_runtime_loading() {
    for mode in ["grid", "explicit"] {
        let runtime = import_navigation(
            &format!(
                r#"
[tileset]
mode = "{mode}"
cell_size = [16, 16]
[[tile]]
id = 0
rect = [0, 0, 16, 16]
collision = "full"
navigation = "full"
[[tile]]
id = 1
rect = [16, 0, 16, 16]
navigation = {{ polygons = [[[1.0, 2.0], [9.0, 2.0], [1.0, 10.0]]], area = 2 }}
[[tile]]
id = 2
rect = [32, 0, 16, 16]
navigation = "none"
[[tile]]
id = 3
rect = [48, 0, 16, 16]
"#
            ),
            None,
        );
        assert_eq!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].collision,
            Some(TileCollision2D::Full)
        );
        assert_eq!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].navigation,
            Some(TileNavigation2D {
                area: 0,
                shape: TileNavigationShape2D::Full
            })
        );
        assert!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[1]
                .collision
                .is_none()
        );
        assert_eq!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[1].navigation,
            Some(TileNavigation2D {
                area: 2,
                shape: TileNavigationShape2D::Polygons(vec![vec![
                    Vec2::new(1.0, 2.0),
                    Vec2::new(9.0, 2.0),
                    Vec2::new(1.0, 10.0)
                ]]),
            })
        );
        assert!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[2]
                .navigation
                .is_none()
        );
        assert!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[3]
                .navigation
                .is_none()
        );
    }
}
