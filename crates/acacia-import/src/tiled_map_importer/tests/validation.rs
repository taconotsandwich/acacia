use super::*;

use super::support::{make_ctx, make_temp_dir};

// -----------------------------------------------------------------------
// Test 8: Infinite map returns error
// -----------------------------------------------------------------------

#[test]
fn infinite_map_returns_error() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let map_json = r#"{
            "version": "1.10", "tiledversion": "1.10.0",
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
        .execute(&mut ctx)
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
// Test 10: Infinite TMX map returns error (exercises the XML path)
// -----------------------------------------------------------------------

#[test]
fn infinite_map_returns_error_tmx() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let map_tmx = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="1">
</map>"#;
    let map_path = dir.join("level.tmx");
    fs::write(&map_path, map_tmx).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let err = TiledMapImporter
        .execute(&mut ctx)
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
