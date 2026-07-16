use super::*;

use super::support::{make_temp_dir, write_solid_png, TMJ_TWO_TILE_LAYERS};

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
