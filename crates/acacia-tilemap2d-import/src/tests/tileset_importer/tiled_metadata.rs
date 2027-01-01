use super::*;
use acacia_core::Vector2;
use acacia_tilemap::tileset::TileCollision2D;

#[test]
fn tsj_metadata_resolves_nested_paths_spacing_and_missing_dimensions() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let descriptor_dir = dir.join("descriptors");
    let metadata_dir = dir.join("metadata").join("tiles");
    let image_dir = dir.join("metadata").join("images");
    fs::create_dir_all(&descriptor_dir).expect("create descriptor directory");
    fs::create_dir_all(&metadata_dir).expect("create metadata directory");
    fs::create_dir_all(&image_dir).expect("create image directory");

    let image_path = image_dir.join("terrain.png");
    write_solid_png(&image_path, 20, 20, [80, 120, 160, 255]);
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
            "image": "../images/terrain.png",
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
    .expect("write TSJ metadata");

    let descriptor_path = descriptor_dir.join("terrain.tilesetimport");
    fs::write(
        &descriptor_path,
        "[tileset]\nmode = \"tiled_json\"\nsource = \"../metadata/tiles/terrain.tsj\"\n",
    )
    .expect("write descriptor");

    let expected_metadata = descriptor_dir.join("../metadata/tiles/terrain.tsj");
    let expected_image = descriptor_dir.join("../metadata/tiles/../images/terrain.png");
    let mut expected_inputs = vec![expected_metadata.clone(), expected_image.clone()];
    expected_inputs.sort();
    let analysis = TilesetImporter
        .analyze(&acacia_import_test_support::requests::analyze_request(
            descriptor_path.to_string_lossy(),
            dir.to_string_lossy(),
        ))
        .expect("analyze tileset");
    assert_eq!(analysis.source_inputs(), expected_inputs.as_slice());

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TilesetImporter
        .execute(&ctx, &mut ())
        .expect("import nested TSJ tileset");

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
        4,
        "decoded 20x20 image should fill omitted dimensions and derive a 2x2 grid"
    );

    let texture = result.outputs.first().expect("primary texture");
    assert_eq!(texture.asset_id, asset_id);
    assert_eq!(texture.subasset, None);
    assert_eq!(
        result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("atlas.acaciadata"))
            .expect("atlas")
            .asset_id,
        ctx.subasset_id("atlas.acaciadata").unwrap()
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("tileset.acaciadata"))
            .expect("tileset")
            .asset_id,
        ctx.subasset_id("tileset.acaciadata").unwrap()
    );

    let tileset_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tileset.acaciadata"))
        .expect("tileset output");
    let bytes = fs::read(&tileset_output.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime = Tileset2DLoader
        .load(&bytes, &mut load_ctx)
        .expect("load emitted tileset");
    assert_eq!(runtime.tile_size().x, 8);
    assert_eq!(runtime.tile_size().y, 8);
    assert_eq!(acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime).len(), 4);
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0]
            .sprite_rect
            .min(),
        Vector2::new(1.0, 1.0)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0]
            .sprite_rect
            .max(),
        Vector2::new(9.0, 9.0)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[1]
            .sprite_rect
            .min(),
        Vector2::new(11.0, 1.0)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[2]
            .sprite_rect
            .min(),
        Vector2::new(1.0, 11.0)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0].collision,
        Some(TileCollision2D::Full)
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[0]
            .properties
            .get("walkable"),
        Some(&acacia_binary::Value::Boolean(false))
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn tsx_metadata_resolves_its_image_and_emits_real_assets() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let metadata_dir = dir.join("metadata");
    let image_dir = dir.join("images");
    fs::create_dir_all(&metadata_dir).expect("create metadata directory");
    fs::create_dir_all(&image_dir).expect("create image directory");

    write_solid_png(&image_dir.join("dungeon.png"), 16, 8, [120, 80, 40, 255]);
    fs::write(
        metadata_dir.join("dungeon.tsx"),
        r#"<tileset version="1.10" name="Dungeon" tilewidth="8" tileheight="8" tilecount="2" columns="2">
            <image source="../images/dungeon.png"/>
            <tile id="1" class="door">
                <properties><property name="locked" type="bool" value="true"/></properties>
            </tile>
        </tileset>"#,
    )
    .expect("write TSX metadata");
    let descriptor_path = dir.join("dungeon.tilesetimport");
    fs::write(
        &descriptor_path,
        "[tileset]\nmode = \"tiled_json\"\nsource = \"metadata/dungeon.tsx\"\n",
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TilesetImporter.execute(&ctx, &mut ()).expect("import TSX tileset");

    for type_name in [
        "acacia.image.texture",
        "acacia.render2d.textureatlas",
        "acacia.tilemap.tileset",
    ] {
        assert!(
            result.outputs.iter().any(|output| output.type_name == type_name),
            "missing {type_name} output"
        );
    }
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.render2d.sprite")
            .count(),
        2
    );

    let tileset_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.tilemap.tileset")
        .expect("tileset output");
    let bytes = fs::read(&tileset_output.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime = Tileset2DLoader
        .load(&bytes, &mut load_ctx)
        .expect("load emitted tileset");
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime)[1]
            .properties
            .get("locked"),
        Some(&acacia_binary::Value::Boolean(true))
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn tiled_metadata_no_op_reimport_keeps_ids_and_hashes_stable() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    write_solid_png(&dir.join("terrain.png"), 16, 16, [20, 40, 60, 255]);
    fs::write(
        dir.join("terrain.tsj"),
        r#"{
            "version": "1.10",
            "name": "Terrain",
            "tilewidth": 8,
            "tileheight": 8,
            "tilecount": 4,
            "columns": 2,
            "image": "terrain.png"
        }"#,
    )
    .expect("write metadata");
    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(
        &descriptor_path,
        "[tileset]\nmode = \"tiled_json\"\nsource = \"terrain.tsj\"\n",
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let import = || {
        let ctx = acacia_import_test_support::requests::execute_request(
            asset_id,
            descriptor_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        TilesetImporter.execute(&ctx, &mut ()).expect("import metadata")
    };
    let first = import();
    let second = import();

    let signature = |result: &ImportResult| {
        result
            .outputs
            .iter()
            .map(|output| {
                (
                    output.asset_id,
                    output.subasset.clone(),
                    acacia_asset::hash_file(Path::new(&output.output_path)).unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(signature(&first), signature(&second));

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn standalone_image_collection_error_is_explicit() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    fs::write(
        dir.join("collection.tsj"),
        r#"{
            "version": "1.10",
            "name": "Collection",
            "tilewidth": 8,
            "tileheight": 8,
            "tilecount": 1,
            "columns": 0,
            "tiles": [{"id": 0, "image": "tile.png"}]
        }"#,
    )
    .expect("write image collection");
    let descriptor_path = dir.join("collection.tilesetimport");
    fs::write(
        &descriptor_path,
        "[tileset]\nmode = \"tiled_json\"\nsource = \"collection.tsj\"\n",
    )
    .expect("write descriptor");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let error = TilesetImporter
        .execute(&ctx, &mut ())
        .expect_err("image collection should fail");
    assert!(error.to_string().contains("image-collection tilesets"));

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// The `tiled_json` slicing path reads the same `[texture] pixels_per_unit`
/// key as the grid path.
#[test]
fn tiled_metadata_tileset_honors_descriptor_pixels_per_unit() {
    for (texture_body, expected) in [("pixels_per_unit = 8.0", 8.0_f32), ("", 100.0_f32)] {
        let dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        write_solid_png(&dir.join("terrain.png"), 16, 16, [80, 120, 160, 255]);
        fs::write(
            dir.join("terrain.tsj"),
            r#"{
                "version": "1.10",
                "name": "Terrain",
                "tilewidth": 8,
                "tileheight": 8,
                "image": "terrain.png",
                "tiles": []
            }"#,
        )
        .expect("write TSJ metadata");

        let descriptor_path = dir.join("terrain.tilesetimport");
        fs::write(
            &descriptor_path,
            format!("[tileset]\nmode = \"tiled_json\"\nsource = \"terrain.tsj\"\n\n[texture]\n{texture_body}\n"),
        )
        .expect("write descriptor");

        let ctx = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            descriptor_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = TilesetImporter.execute(&ctx, &mut ()).expect("import TSJ tileset");
        let sprite = result
            .outputs
            .iter()
            .find(|output| output.type_name == "acacia.render2d.sprite")
            .expect("TSJ slicing emits at least one sprite");
        assert_eq!(
            read_stored_sprite(&sprite.output_path).pixels_per_unit,
            expected,
            "descriptor body: {texture_body:?}"
        );

        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
