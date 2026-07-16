use super::*;
use acacia_asset::{ImportContext, PlatformProfile};
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_tilemap::loader::TilesetLoader;
use image::ImageEncoder;

fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-tileset-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_solid_png(path: &Path, w: u32, h: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

// -----------------------------------------------------------------------
// Test (a): grid emits one sprite per tile and a tileset
// -----------------------------------------------------------------------

#[test]
fn grid_emits_one_sprite_per_tile_and_a_tileset() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let png_path = dir.join("terrain.png");
    write_solid_png(&png_path, 64, 64, [255, 128, 0, 255]);

    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(
        &descriptor_path,
        r#"
[tileset]
mode = "grid"
cell_size = [16, 16]
"#,
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();

    let result = TilesetImporter
        .import(&mut ctx)
        .expect("import should succeed");

    // Count by type_name: 1 Texture + 16 Sprite + 1 TextureAtlas + 1 Tileset = 19
    let texture_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Texture")
        .count();
    let sprite_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Sprite")
        .count();
    let atlas_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "TextureAtlas")
        .count();
    let tileset_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Tileset")
        .count();

    assert_eq!(texture_count, 1, "expected 1 Texture output");
    assert_eq!(sprite_count, 16, "expected 16 Sprite outputs (4x4 grid)");
    assert_eq!(atlas_count, 1, "expected 1 TextureAtlas output");
    assert_eq!(tileset_count, 1, "expected 1 Tileset output");

    // Verify the .tileset TOML round-trips through TilesetLoader.
    let tileset_output = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("tileset"))
        .expect("tileset output");
    let tileset_bytes = fs::read(&tileset_output.output_path).expect("read tileset file");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime_tileset = TilesetLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("TilesetLoader should parse the emitted .tileset file");
    assert_eq!(runtime_tileset.tiles.len(), 16);
    assert_eq!(runtime_tileset.tile_size.x, 16);
    assert_eq!(runtime_tileset.tile_size.y, 16);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test (b): per-tile collision and properties carried to StoredTileset
// -----------------------------------------------------------------------

#[test]
fn per_tile_collision_and_properties_carried_to_stored_tileset() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("tiles.png"), 64, 64, [0, 128, 255, 255]);
    fs::write(
        &dir.join("tiles.tilesetimport"),
        r#"
[tileset]
mode = "grid"
cell_size = [16, 16]

[[tile]]
id = 0
collision = "full"

[tile.properties]
walkable = false
"#,
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        dir.join("tiles.tilesetimport")
            .to_string_lossy()
            .to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();

    let result = TilesetImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let tileset_output = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("tileset"))
        .expect("tileset output");
    let tileset_bytes = fs::read(&tileset_output.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime_tileset = TilesetLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("TilesetLoader should parse the emitted .tileset file");

    use acacia_tilemap::tileset::TileCollision;
    assert_eq!(
        runtime_tileset.tiles[0].collision,
        Some(TileCollision::Full),
        "tile 0 should have Full collision"
    );
    assert_eq!(
        runtime_tileset.tiles[0].properties.get("walkable"),
        Some(&toml::Value::Boolean(false)),
        "tile 0 should carry the 'walkable' property"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Explicit mode: authored cell_size is the placement pitch
// -----------------------------------------------------------------------

#[test]
fn explicit_mode_tile_size_is_the_authored_cell_size_not_the_max_rect() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("tiles.png"), 256, 256, [0, 200, 0, 255]);
    // One cell-sized floor and one oversized (anchored) tree: the tree's
    // 64x192 rect must NOT leak into the tileset's placement pitch.
    fs::write(
        &dir.join("tiles.tilesetimport"),
        r#"
[tileset]
mode = "explicit"
cell_size = [64, 32]

[[tile]]
id = 0
rect = [0, 0, 64, 32]

[[tile]]
id = 1
rect = [64, 0, 64, 192]
anchor = [32.0, 176.0]
"#,
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        dir.join("tiles.tilesetimport")
            .to_string_lossy()
            .to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();

    let result = TilesetImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let tileset_output = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("tileset"))
        .expect("tileset output");
    let tileset_bytes = fs::read(&tileset_output.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime_tileset = TilesetLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("TilesetLoader should parse the emitted .tileset file");
    assert_eq!(runtime_tileset.tile_size.x, 64);
    assert_eq!(
        runtime_tileset.tile_size.y, 32,
        "pitch must come from cell_size, not the tallest sprite rect"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn explicit_mode_without_cell_size_is_rejected() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("tiles.png"), 64, 64, [200, 0, 0, 255]);
    fs::write(
        &dir.join("tiles.tilesetimport"),
        r#"
[tileset]
mode = "explicit"

[[tile]]
id = 0
rect = [0, 0, 16, 16]
"#,
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        dir.join("tiles.tilesetimport")
            .to_string_lossy()
            .to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();

    let err = match TilesetImporter.import(&mut ctx) {
        Ok(_) => panic!("import must fail without cell_size"),
        Err(err) => err,
    };
    assert!(
        err.to_string().contains("cell_size"),
        "error should name the missing key, got: {err}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test (c): source image added as input file for fingerprinting
// -----------------------------------------------------------------------

#[test]
fn source_image_added_as_input_file_for_fingerprinting() {
    let dir = make_temp_dir();

    let png_path = dir.join("terrain.png");
    fs::write(&png_path, b"fake").expect("write fake png");

    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(
        &descriptor_path,
        "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n",
    )
    .expect("write descriptor");

    let result = TilesetImporter.input_files_for(&descriptor_path, &dir);
    assert_eq!(
        result,
        vec![png_path],
        "input_files_for should return the sibling PNG"
    );

    fs::remove_dir_all(&dir).ok();
}

// -----------------------------------------------------------------------
// Test (d): tiled_json mode returns not-implemented error
// -----------------------------------------------------------------------

#[test]
fn tiled_json_mode_returns_not_implemented_error() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 16, 16, [0, 0, 0, 255]);
    fs::write(
        &dir.join("terrain.tilesetimport"),
        r#"
[tileset]
mode = "tiled_json"
source = "terrain.tsj"
"#,
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        dir.join("terrain.tilesetimport")
            .to_string_lossy()
            .to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();

    let err = TilesetImporter
        .import(&mut ctx)
        .err()
        .expect("tiled_json should return error");
    match err {
        AssetRegistryError::Import(msg) => {
            assert!(
                msg.contains("not yet implemented"),
                "error should mention 'not yet implemented', got: {msg}"
            );
        }
        other => panic!("unexpected error kind: {other:?}"),
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test (e): missing mode returns required error
// -----------------------------------------------------------------------

#[test]
fn missing_mode_returns_required_error() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // Sibling PNG must exist so the importer doesn't bail on source lookup
    // before it parses the descriptor — we want the mode-missing error, not
    // the source-missing error.
    write_solid_png(&dir.join("terrain.png"), 16, 16, [0, 0, 0, 255]);
    fs::write(
        &dir.join("terrain.tilesetimport"),
        b"[tileset]\nname_prefix = \"wall\"\n",
    )
    .expect("write descriptor");

    let registry = crate::ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&dir, &cache_dir);
    let err = pipeline
        .import_file(&dir.join("terrain.tilesetimport"))
        .expect_err("expected mode-required error");

    let msg = err.to_string();
    assert!(
        msg.contains("mode"),
        "expected error mentioning `mode`, got: {msg}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test (f): missing source image returns error
// -----------------------------------------------------------------------

#[test]
fn missing_source_image_returns_error() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // Write the descriptor but NO sibling PNG.
    fs::write(
        &dir.join("ghost.tilesetimport"),
        "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n",
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        dir.join("ghost.tilesetimport")
            .to_string_lossy()
            .to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.active_profile = PlatformProfile::default();

    let err = TilesetImporter
        .import(&mut ctx)
        .err()
        .expect("missing image should return error");
    match err {
        AssetRegistryError::Import(msg) => {
            assert!(
                msg.contains("no source image found"),
                "error should mention 'no source image found', got: {msg}"
            );
        }
        other => panic!("unexpected error kind: {other:?}"),
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test (g): no-op reimport is silent when nothing changed
// -----------------------------------------------------------------------

#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("tiles.png"), 32, 16, [100, 100, 100, 255]);
    fs::write(
        &dir.join("tiles.tilesetimport"),
        "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n",
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let make_ctx = || {
        let mut ctx = ImportContext::new(
            asset_id,
            dir.join("tiles.tilesetimport")
                .to_string_lossy()
                .to_string(),
            cache_dir.to_string_lossy().to_string(),
        );
        ctx.active_profile = PlatformProfile::default();
        ctx
    };

    let mut ctx1 = make_ctx();
    let result1 = TilesetImporter.import(&mut ctx1).expect("first import");

    let mut ctx2 = make_ctx();
    let result2 = TilesetImporter.import(&mut ctx2).expect("second import");

    assert_eq!(
        result1.output_hash, result2.output_hash,
        "reimport of identical content should produce the same hash"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
