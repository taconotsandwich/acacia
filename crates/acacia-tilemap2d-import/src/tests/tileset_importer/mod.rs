use super::*;
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_tilemap::loader::Tileset2DLoader;
use image::ImageEncoder;

mod companion_normal;
mod navigation;
mod occluder;
mod tiled_metadata;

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

fn read_stored_sprite(path: &str) -> acacia_render2d::sprite_asset::StoredSprite {
    let bytes = fs::read(path).expect("read sprite cache");
    acacia_binary::from_value(acacia_binary::binary_value::decode(&bytes).expect("decode sprite AVAL"))
        .expect("convert sprite value")
}

/// Import a 2x2 grid tileset whose descriptor carries `texture_body` in its
/// `[texture]` table, and report the `pixels_per_unit` baked into a tile sprite.
fn grid_tileset_pixels_per_unit(texture_body: &str) -> Result<f32, AssetRegistryError> {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [255, 128, 0, 255]);
    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(
        &descriptor_path,
        format!("[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n\n[texture]\n{texture_body}\n"),
    )
    .expect("write descriptor");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let outcome = TilesetImporter.execute(&ctx, &mut ()).map(|result| {
        let sprite = result
            .outputs
            .iter()
            .find(|output| output.type_name == "acacia.render2d.sprite")
            .expect("grid slicing emits at least one sprite");
        read_stored_sprite(&sprite.output_path).pixels_per_unit
    });

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
    outcome
}

#[test]
fn tileset_descriptor_sets_pixels_per_unit() {
    assert_eq!(
        grid_tileset_pixels_per_unit("pixels_per_unit = 16.0").expect("an explicit pixels_per_unit must import"),
        16.0
    );
    assert_eq!(
        grid_tileset_pixels_per_unit("").expect("an omitted pixels_per_unit must import"),
        100.0
    );
    for invalid in ["0.0", "-8.0", "nan", "inf"] {
        let error = grid_tileset_pixels_per_unit(&format!("pixels_per_unit = {invalid}"))
            .expect_err("an invalid pixels_per_unit must be rejected");
        assert!(
            error
                .to_string()
                .contains("texture.pixels_per_unit must be finite and greater than zero"),
            "unexpected error for pixels_per_unit = {invalid}: {error}"
        );
    }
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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        descriptor_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = TilesetImporter.execute(&ctx, &mut ()).expect("import should succeed");

    // Count by type_name: 1 Texture + 16 Sprite + 1 TextureAtlas + 1 Tileset2D = 19
    let texture_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.image.texture")
        .count();
    let sprite_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.render2d.sprite")
        .count();
    let atlas_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.render2d.textureatlas")
        .count();
    let tileset_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.tilemap.tileset")
        .count();

    assert_eq!(texture_count, 1, "expected 1 Texture output");
    assert_eq!(sprite_count, 16, "expected 16 Sprite outputs (4x4 grid)");
    assert_eq!(atlas_count, 1, "expected 1 TextureAtlas output");
    assert_eq!(tileset_count, 1, "expected 1 Tileset2D output");

    // Verify the baked tileset payload round-trips through Tileset2DLoader.
    let tileset_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.tilemap.tileset")
        .expect("tileset output");
    let tileset_bytes = fs::read(&tileset_output.output_path).expect("read tileset file");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime_tileset = Tileset2DLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("Tileset2DLoader should parse the emitted tileset");
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime_tileset).len(),
        16
    );
    assert_eq!(runtime_tileset.tile_size().x, 16);
    assert_eq!(runtime_tileset.tile_size().y, 16);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test (b): per-tile collision and properties carried to StoredTileset2D
// -----------------------------------------------------------------------

#[test]
fn per_tile_collision_and_properties_carried_to_stored_tileset() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("tiles.png"), 64, 64, [0, 128, 255, 255]);
    fs::write(
        dir.join("tiles.tilesetimport"),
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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        dir.join("tiles.tilesetimport").to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = TilesetImporter.execute(&ctx, &mut ()).expect("import should succeed");

    let tileset_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.tilemap.tileset")
        .expect("tileset output");
    let tileset_bytes = fs::read(&tileset_output.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime_tileset = Tileset2DLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("Tileset2DLoader should parse the emitted tileset");

    use acacia_tilemap::tileset::TileCollision2D;
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime_tileset)[0].collision,
        Some(TileCollision2D::Full),
        "tile 0 should have Full collision"
    );
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&runtime_tileset)[0]
            .properties
            .get("walkable"),
        Some(&acacia_binary::Value::Boolean(false)),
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
        dir.join("tiles.tilesetimport"),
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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        dir.join("tiles.tilesetimport").to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = TilesetImporter.execute(&ctx, &mut ()).expect("import should succeed");

    let tileset_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.tilemap.tileset")
        .expect("tileset output");
    let tileset_bytes = fs::read(&tileset_output.output_path).expect("read tileset");
    let mut load_ctx = LoadContext::new(asset_id);
    let runtime_tileset = Tileset2DLoader
        .load(&tileset_bytes, &mut load_ctx)
        .expect("Tileset2DLoader should parse the emitted tileset");
    assert_eq!(runtime_tileset.tile_size().x, 64);
    assert_eq!(
        runtime_tileset.tile_size().y,
        32,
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
        dir.join("tiles.tilesetimport"),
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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        dir.join("tiles.tilesetimport").to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let err = match TilesetImporter.execute(&ctx, &mut ()) {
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
// Test (c): source image declared as a complete action input
// -----------------------------------------------------------------------

#[test]
fn source_image_is_declared_as_an_action_input() {
    let dir = make_temp_dir();

    let png_path = dir.join("terrain.png");
    fs::write(&png_path, b"fake").expect("write fake png");

    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(&descriptor_path, "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n").expect("write descriptor");

    let analysis = TilesetImporter
        .analyze(&acacia_import_test_support::requests::analyze_request(
            descriptor_path.to_string_lossy(),
            dir.to_string_lossy(),
        ))
        .expect("analyze tileset");
    assert_eq!(
        analysis.source_inputs(),
        &[png_path],
        "analysis should return the sibling PNG"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn strict_import_input_paths_use_only_the_active_tileset_mode() {
    let dir = make_temp_dir();
    let png_path = dir.join("terrain.png");
    fs::write(&png_path, b"fake").expect("write fake png");
    let descriptor_path = dir.join("terrain.tilesetimport");
    fs::write(
        &descriptor_path,
        r#"
[tileset]
mode = "grid"
cell_size = [16, 16]

[platform.web]
tileset.mode = "tiled_json"
tileset.source = "inactive.tsj"
"#,
    )
    .expect("write descriptor");

    let analysis = TilesetImporter
        .analyze(&acacia_import_test_support::requests::analyze_request(
            descriptor_path.to_string_lossy(),
            dir.to_string_lossy(),
        ))
        .expect("analyze active tileset mode");

    assert_eq!(analysis.source_inputs(), &[png_path]);
    fs::remove_dir_all(&dir).ok();
}

// -----------------------------------------------------------------------
// Test (e): missing mode returns required error
// -----------------------------------------------------------------------

#[test]
fn missing_mode_returns_required_error() {
    let cache_dir = make_temp_dir();
    let dir = cache_dir.join("assets");
    fs::create_dir_all(&dir).expect("create asset directory");

    // Sibling PNG must exist so the importer doesn't bail on source lookup
    // before it parses the descriptor — we want the mode-missing error, not
    // the source-missing error.
    write_solid_png(&dir.join("terrain.png"), 16, 16, [0, 0, 0, 255]);
    fs::write(
        dir.join("terrain.tilesetimport"),
        b"[tileset]\nname_prefix = \"wall\"\n",
    )
    .expect("write descriptor");

    let descriptor = dir.join("terrain.tilesetimport");
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        descriptor.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    );
    let err = TilesetImporter
        .execute(&request, &mut ())
        .expect_err("expected mode-required error");

    let msg = err.to_string();
    assert!(msg.contains("mode"), "expected error mentioning `mode`, got: {msg}");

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
        dir.join("ghost.tilesetimport"),
        "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n",
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        dir.join("ghost.tilesetimport").to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let err = TilesetImporter
        .execute(&ctx, &mut ())
        .expect_err("missing image should return error");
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
        dir.join("tiles.tilesetimport"),
        "[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n",
    )
    .expect("write descriptor");

    let asset_id = AssetId::new();
    let make_ctx = || {
        acacia_import_test_support::requests::execute_request(
            asset_id,
            dir.join("tiles.tilesetimport").to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        )
    };

    let ctx1 = make_ctx();
    let result1 = TilesetImporter.execute(&ctx1, &mut ()).expect("first import");

    let ctx2 = make_ctx();
    let result2 = TilesetImporter.execute(&ctx2, &mut ()).expect("second import");

    assert_eq!(
        acacia_asset::hash_file(Path::new(&result1.outputs[0].output_path)).unwrap(),
        acacia_asset::hash_file(Path::new(&result2.outputs[0].output_path)).unwrap(),
        "reimport of identical content should produce the same hash"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn non_block_aligned_tileset_falls_back_to_rgba8_under_bc7() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("odd.png"), 17, 17, [180, 90, 40, 255]);
    fs::write(
        dir.join("odd.tilesetimport"),
        "[tileset]\nmode = \"grid\"\ncell_size = [17, 17]\n\n[texture]\nformat = \"bc\"\n",
    )
    .expect("write descriptor");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        dir.join("odd.tilesetimport").to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = TilesetImporter
        .execute(&ctx, &mut ())
        .expect("non-4x4 tileset must fall back cleanly to RGBA8");
    let tex_bytes = fs::read(&result.outputs[0].output_path).expect("read ATEX");
    let mut load_ctx = LoadContext::new(result.outputs[0].asset_id);
    load_ctx.extension = Some("acaciadata".to_string());
    let image = acacia_image::ImageLoader
        .load(&tex_bytes, &mut load_ctx)
        .expect("ATEX loads");
    assert_eq!(
        acacia_image::engine::texture_format(&image),
        acacia_image::ImageFormat::Rgba8
    );
    assert_eq!(image.mip_level_count(), 1);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn tiled_tileset_emit_preserves_filter_alpha_and_linear_premultiply() {
    use acacia_core::{FilterMode, TextureColorSpace, TextureWrapMode};
    use acacia_import_support::compression::FORMAT_RGBA8;
    use acacia_render2d::sprite_asset::{SpriteAlphaEncoding, StoredTextureAtlas};

    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let img_path = dir.join("tiles.png");
    write_solid_png(&img_path, 5, 5, [200, 100, 0, 128]);
    let tsj_path = dir.join("tiles.tsj");
    fs::write(&tsj_path, b"{}").expect("write placeholder tsj");

    let tileset = crate::tiled_tileset::TiledTileset {
        name: "LinearTiles".to_string(),
        tile_width: 5,
        tile_height: 5,
        spacing: 0,
        margin: 0,
        tile_count: 1,
        columns: 1,
        image: crate::tiled_tileset::TilesetImage {
            source: "tiles.png".to_string(),
            width: 5,
            height: 5,
        },
        tiles: Vec::new(),
        properties: std::collections::BTreeMap::new(),
        transformations: acacia_tilemap_core::AutoTileTransforms::default(),
        wang_sets: Vec::new(),
    };
    let scope = crate::tiled_tileset_emit::TiledTilesetAssetScope::standalone();
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        tsj_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let emitted = crate::tiled_tileset_emit::emit_tiled_tileset_assets(
        &ctx,
        &tileset,
        &img_path,
        None,
        &[],
        &scope,
        crate::tiled_tileset_emit::TiledTilesetTextureSettings {
            format: acacia_asset::TextureFormatOverride::Bc,
            color_space: TextureColorSpace::Linear,
            premultiplied: true,
            pixels_per_unit: 16.0,
            filter: FilterMode::Linear,
            wrap: TextureWrapMode::Clamp,
        },
    )
    .expect("emit tiled tileset assets");

    let tex_bytes = fs::read(&emitted.outputs[0].output_path).expect("read ATEX");
    assert_eq!(u32::from_le_bytes(tex_bytes[16..20].try_into().unwrap()), FORMAT_RGBA8);
    let pixel = &tex_bytes[28..32];
    assert!(
        (pixel[0] as i16 - 100).abs() <= 1 && (pixel[1] as i16 - 50).abs() <= 1 && pixel[3] == 128,
        "expected linear premultiplied RGBA ~[100, 50, 0, 128], got {pixel:?}",
    );

    let atlas_out = emitted
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("atlas.acaciadata"))
        .expect("atlas output");
    let atlas_bytes = fs::read(&atlas_out.output_path).expect("read atlas");
    let stored: StoredTextureAtlas =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas"))
            .expect("deserialize atlas");
    assert_eq!(stored.filter_mode, FilterMode::Linear);
    assert_eq!(stored.alpha_mode, SpriteAlphaEncoding::Premultiplied);

    let straight = crate::tiled_tileset_emit::emit_tiled_tileset_assets(
        &ctx,
        &tileset,
        &img_path,
        None,
        &[],
        &crate::tiled_tileset_emit::TiledTilesetAssetScope::map(1),
        crate::tiled_tileset_emit::TiledTilesetTextureSettings {
            format: acacia_asset::TextureFormatOverride::Original,
            color_space: TextureColorSpace::Srgb,
            premultiplied: false,
            pixels_per_unit: 16.0,
            filter: FilterMode::Nearest,
            wrap: TextureWrapMode::Clamp,
        },
    )
    .expect("emit straight tiled tileset");
    let straight_atlas = straight
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("atlas/1.acaciadata"))
        .expect("straight atlas");
    let straight_bytes = fs::read(&straight_atlas.output_path).expect("read straight atlas");
    let stored_straight: StoredTextureAtlas =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&straight_bytes).expect("decode"))
            .expect("deserialize");
    assert_eq!(stored_straight.filter_mode, FilterMode::Nearest);
    assert_eq!(stored_straight.alpha_mode, SpriteAlphaEncoding::Straight);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
