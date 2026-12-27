use super::*;
use crate::tiled_map_importer::TiledMapImporter;

#[test]
fn grid_tileset_auto_discovers_and_emits_companion_normal_map() {
    for suffix in ["_n", "_normal"] {
        let dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let color_png = dir.join("terrain.png");
        let normal_png = dir.join(format!("terrain{suffix}.png"));
        write_solid_png(&color_png, 32, 32, [200, 100, 50, 255]);
        // Non-opaque alpha verifies normal maps are never premultiplied and stay linear.
        write_solid_png(&normal_png, 32, 32, [230, 179, 204, 128]);

        let descriptor_path = dir.join("terrain.tilesetimport");
        fs::write(
            &descriptor_path,
            "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n\n[texture]\nformat = \"original\"\n",
        )
        .expect("write descriptor");

        let analysis = TilesetImporter
            .analyze(&acacia_import_test_support::requests::analyze_request(
                descriptor_path.to_string_lossy(),
                dir.to_string_lossy(),
            ))
            .expect("analyze tileset with companion normal");
        assert!(
            analysis.source_inputs().contains(&color_png),
            "analysis must include color image"
        );
        assert!(
            analysis.source_inputs().contains(&normal_png),
            "analysis must include companion normal image {suffix}"
        );

        let asset_id = AssetId::new();
        let ctx = acacia_import_test_support::requests::execute_request(
            asset_id,
            descriptor_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = TilesetImporter
            .execute(&ctx, &mut ())
            .expect("import tileset with companion normal");

        let normal_out = result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("normal_atlas.acaciadata"))
            .expect("companion normal atlas texture output");
        assert_eq!(normal_out.type_name, "acacia.image.texture");
        let normal_bytes = fs::read(&normal_out.output_path).expect("read normal ATEX");
        let pixel = &normal_bytes[28..32];
        assert_eq!(
            pixel,
            &[230, 179, 204, 128],
            "normal map ATEX must stay linear and un-premultiplied"
        );

        let tileset_out = result
            .outputs
            .iter()
            .find(|output| output.type_name == "acacia.tilemap.tileset")
            .expect("tileset output");
        assert!(
            tileset_out.dependencies.contains(&normal_out.asset_id),
            "tileset output must record companion normal dependency"
        );

        let tileset_bytes = fs::read(&tileset_out.output_path).expect("read tileset");
        let mut load_ctx = LoadContext::new(asset_id);
        let runtime = Tileset2DLoader
            .load(&tileset_bytes, &mut load_ctx)
            .expect("load tileset with normal atlas");
        assert_eq!(
            acacia_tilemap::engine::tilemap2d::tileset_2d_normal_atlas_id(&runtime),
            Some(normal_out.asset_id)
        );
        assert!(load_ctx.dependencies.contains(&normal_out.asset_id));

        let sprite_out = result
            .outputs
            .iter()
            .find(|output| output.type_name == "acacia.render2d.sprite")
            .expect("sprite output");
        assert_eq!(
            read_stored_sprite(&sprite_out.output_path).normal_map,
            Some(normal_out.asset_id)
        );

        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}

#[test]
fn tileset_descriptor_explicit_normal_map_overrides_auto_discovery() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("tiles.png"), 16, 16, [120, 120, 120, 255]);
    write_solid_png(&dir.join("tiles_n.png"), 16, 16, [10, 20, 30, 255]);
    let custom_normal = dir.join("custom_normals.png");
    write_solid_png(&custom_normal, 16, 16, [200, 150, 250, 255]);

    let descriptor_path = dir.join("tiles.tilesetimport");
    fs::write(
        &descriptor_path,
        r#"
[tileset]
mode = "grid"
cell_size = [16, 16]

[texture]
format = "original"
normal_map = "custom_normals.png"
"#,
    )
    .expect("write descriptor");

    let analysis = TilesetImporter
        .analyze(&acacia_import_test_support::requests::analyze_request(
            descriptor_path.to_string_lossy(),
            dir.to_string_lossy(),
        ))
        .expect("analyze explicit normal");
    assert!(analysis.source_inputs().contains(&custom_normal));

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TilesetImporter.execute(&ctx, &mut ()).expect("import explicit normal");
    let normal_out = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("normal_atlas.acaciadata"))
        .expect("normal atlas output");
    let bytes = fs::read(&normal_out.output_path).expect("read normal ATEX");
    assert_eq!(&bytes[28..32], &[200, 150, 250, 255]);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn tiled_map_importer_discovers_and_emits_companion_normal_map_for_tileset() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let sheet_png = dir.join("sheet.png");
    let normal_png = dir.join("sheet_n.png");
    write_solid_png(&sheet_png, 16, 16, [180, 180, 180, 255]);
    write_solid_png(&normal_png, 16, 16, [128, 255, 128, 255]);

    let map_path = dir.join("level.tmj");
    fs::write(
        &map_path,
        r#"{
            "type": "map",
            "version": "1.10",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 1,
            "height": 1,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [{
                "firstgid": 1,
                "name": "Sheet",
                "tilewidth": 16,
                "tileheight": 16,
                "tilecount": 1,
                "columns": 1,
                "image": "sheet.png",
                "imagewidth": 16,
                "imageheight": 16
            }],
            "layers": [{
                "id": 1,
                "name": "Ground",
                "type": "tilelayer",
                "width": 1,
                "height": 1,
                "visible": true,
                "opacity": 1,
                "x": 0,
                "y": 0,
                "encoding": "csv",
                "data": [1]
            }]
        }"#,
    )
    .expect("write tmj");

    let analysis = TiledMapImporter
        .analyze(&acacia_import_test_support::requests::analyze_request(
            map_path.to_string_lossy(),
            dir.to_string_lossy(),
        ))
        .expect("analyze tmj");
    assert!(
        analysis.source_inputs().contains(&normal_png),
        "TiledMapImporter analyze must track companion normal map"
    );

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        map_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TiledMapImporter.execute(&ctx, &mut ()).expect("import tmj");

    let normal_out = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("normal_texture/1.acaciadata"))
        .expect("companion normal texture output for tileset firstgid 1");
    let tileset_out = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tileset/1.acaciadata"))
        .expect("tileset output");
    assert!(tileset_out.dependencies.contains(&normal_out.asset_id));

    let tileset_bytes = fs::read(&tileset_out.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime = Tileset2DLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("load Tiled tileset with normal");
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_normal_atlas_id(&runtime),
        Some(normal_out.asset_id)
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn tileset_importer_rejects_normal_map_escaping_asset_root_or_backslash() {
    let parent = make_temp_dir();
    let asset_dir = parent.join("assets");
    fs::create_dir_all(&asset_dir).expect("create asset dir");
    let cache_dir = make_temp_dir();

    let outside_normal = parent.join("outside_n.png");
    write_solid_png(&outside_normal, 16, 16, [128, 128, 255, 255]);
    write_solid_png(&asset_dir.join("tiles.png"), 16, 16, [100, 100, 100, 255]);

    for bad_path in ["../outside_n.png", "sub\\normal.png"] {
        let descriptor_path = asset_dir.join("tiles.tilesetimport");
        fs::write(
            &descriptor_path,
            format!(
                "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n\n[texture]\nnormal_map = {:?}\n",
                bad_path
            ),
        )
        .expect("write descriptor");

        let analyze_err = TilesetImporter.analyze(&acacia_import_test_support::requests::analyze_request(
            descriptor_path.to_string_lossy(),
            asset_dir.to_string_lossy(),
        ));
        assert!(analyze_err.is_err(), "analyze must reject {bad_path}");

        let ctx = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            descriptor_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let exec_err = TilesetImporter.execute(&ctx, &mut ());
        assert!(exec_err.is_err(), "execute must reject {bad_path}");
    }

    #[cfg(unix)]
    {
        let descriptor_path = asset_dir.join("tiles.tilesetimport");
        fs::write(&descriptor_path, "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n").expect("write descriptor");
        std::os::unix::fs::symlink(&outside_normal, asset_dir.join("tiles_n.png")).expect("create symlink");

        let analyze_err = TilesetImporter.analyze(&acacia_import_test_support::requests::analyze_request(
            descriptor_path.to_string_lossy(),
            asset_dir.to_string_lossy(),
        ));
        assert!(
            analyze_err.is_err(),
            "analyze must reject companion normal symlink escaping asset root"
        );

        let ctx = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            descriptor_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let exec_err = TilesetImporter.execute(&ctx, &mut ());
        assert!(
            exec_err.is_err(),
            "execute must reject companion normal symlink escaping asset root"
        );
    }

    fs::remove_dir_all(&parent).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
