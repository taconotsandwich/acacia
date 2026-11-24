use super::*;

use super::support::{TMJ_TWO_TILE_LAYERS, make_temp_dir, write_solid_png};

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
        acacia_import_test_support::requests::execute_request(
            asset_id,
            map_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        )
    };

    let ctx1 = make_ctx_fn();
    let result1 = TiledMapImporter
        .execute(&ctx1, &mut ())
        .expect("first import");

    let ctx2 = make_ctx_fn();
    let result2 = TiledMapImporter
        .execute(&ctx2, &mut ())
        .expect("second import");

    assert_eq!(
        acacia_asset::hash_file(Path::new(&result1.outputs[0].output_path)).unwrap(),
        acacia_asset::hash_file(Path::new(&result2.outputs[0].output_path)).unwrap(),
        "reimport of identical content should produce the same hash"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn external_tileset_no_op_reimport_keeps_ids_and_hashes_stable() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    write_solid_png(&dir.join("terrain.png"), 16, 16, [100, 150, 200, 255]);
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
    .expect("write external tileset");
    let map_path = dir.join("level.tmj");
    fs::write(
        &map_path,
        r#"{
            "version": "1.10",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 1,
            "tilewidth": 8,
            "tileheight": 8,
            "tilesets": [{"firstgid": 1, "source": "terrain.tsj"}],
            "layers": [{"type": "tilelayer", "id": 1, "name": "ground",
                        "width": 2, "height": 1, "encoding": "csv", "data": [1, 4]}]
        }"#,
    )
    .expect("write map");

    let asset_id = AssetId::new();
    let import = || {
        let ctx = acacia_import_test_support::requests::execute_request(
            asset_id,
            map_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        TiledMapImporter
            .execute(&ctx, &mut ())
            .expect("import external map")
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
