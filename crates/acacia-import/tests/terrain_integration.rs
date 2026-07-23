#![cfg(feature = "acacia-terrain")]

//! Integration tests for the terrain source-image import path.
//!
//! Covers the `.terrainimport` sidecar routing added in the terrain import
//! wiring: sidecar-declared heightmaps (with companion splatmap / hole-mask /
//! detail-density images) converting through `acacia_terrain_import`, split
//! mode emitting subasset tiles, the `.terrain-tile` copy-through path, and the
//! fingerprint behaviour (no-op reimport stays silent, sidecar edits
//! reimport). Mirrors `sprite_integration.rs`'s shape.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, AssetKey, ImportAnalyzeRequest, ImportExecuteRequest, ImportTarget, Importer,
};
use acacia_core::AssetId;
use acacia_import::{ImageImporter, ImporterRegistry};
use acacia_terrain::HeightmapFormat;
use acacia_terrain_import::TileImportInput;
use image::ImageEncoder;

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir()
        .join(format!("acacia-terrain-int-{label}-{id}"))
        .join("assets");
    fs::create_dir_all(&path).expect("create temp dir");
    path
}

fn execute_request(
    asset_id: AssetId,
    source: &Path,
    output_dir: &Path,
    asset_dir: &Path,
    source_registry_path: &str,
    target: ImportTarget,
) -> ImportExecuteRequest {
    let source_key = AssetKey::project(source_registry_path).unwrap();
    let asset_ids_by_path = BTreeMap::from([(source_key.clone(), asset_id)]);
    ImportExecuteRequest::new(
        asset_id,
        source.to_string_lossy(),
        output_dir.to_string_lossy(),
        asset_dir.to_string_lossy(),
        source_key,
        asset_ids_by_path,
        acacia_asset::ImporterSettings::empty(),
        target,
    )
    .unwrap()
}

fn write_luma_png(path: &Path, size: u32, pixel: impl Fn(u32, u32) -> u8) {
    let pixels: Vec<u8> = (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .map(|(x, y)| pixel(x, y))
        .collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, size, size, image::ExtendedColorType::L8)
        .expect("encode luma png");
    fs::write(path, &buf).expect("write png");
}

fn write_rgba_png(path: &Path, size: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..size * size).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, size, size, image::ExtendedColorType::Rgba8)
        .expect("encode rgba png");
    fs::write(path, &buf).expect("write png");
}

fn open(path: &Path) -> image::DynamicImage {
    image::open(path).expect("open fixture image")
}

/// A sidecar with a non-heightmap role must fall through to the ordinary
/// texture pipeline: the terrain path only claims declared heightmaps.
#[test]
fn non_heightmap_role_sidecar_falls_through_to_texture() {
    let asset_dir = temp_dir("fallthrough");
    let cache_dir = temp_dir("fallthrough-cache");
    let source = asset_dir.join("splat.png");
    write_rgba_png(&source, 4, [255, 0, 0, 255]);
    fs::write(
        asset_dir.join("splat.png.terrainimport"),
        "role = \"splatmap\"\nresolution = 4\ntile_world_size = 3.0\nheight_range = [0.0, 1.0]\n",
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/splat.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&mut ctx).expect("import");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "Texture");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// A heightmap sidecar with companion images converts through
/// `acacia_terrain_import::import_tile`; the emitted blob must be
/// byte-identical to calling the library directly.
#[test]
fn heightmap_sidecar_converts_source_image_to_terrain_tile() {
    let asset_dir = temp_dir("heightmap");
    let cache_dir = temp_dir("heightmap-cache");
    let resolution = 5u32;
    let source = asset_dir.join("height.png");
    write_luma_png(&source, resolution, |x, y| ((x + y * 5) * 9) as u8);
    write_rgba_png(&asset_dir.join("splat0.png"), resolution, [200, 20, 0, 255]);
    write_luma_png(&asset_dir.join("holes.png"), resolution, |x, y| {
        if x == 2 && y == 2 {
            255
        } else {
            0
        }
    });
    write_luma_png(&asset_dir.join("detail.png"), resolution, |_, _| 42);
    fs::write(
        source.with_file_name("height.png.terrainimport"),
        r#"
role = "heightmap"
resolution = 5
tile_world_size = 4.0
height_range = [0.0, 1.0]
tile_x = 3
tile_y = 4
splatmaps = ["splat0.png"]
holes = "holes.png"
detail_density = "detail.png"
"#,
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/height.png",
        ImportTarget::default(),
    );
    let analysis = importer
        .analyze(&ImportAnalyzeRequest {
            source_path: source.to_string_lossy().to_string(),
            asset_dir: asset_dir.to_string_lossy().to_string(),
            settings: acacia_asset::ImporterSettings::empty(),
            target: ImportTarget::default(),
        })
        .expect("analyze terrain heightmap");
    let result = importer.execute(&mut ctx).expect("import");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "TerrainTileData");

    let expected = acacia_terrain_import::import_tile(TileImportInput {
        coord: glam::UVec2::new(3, 4),
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 4.0,
        r32_height_range: None,
        heightmap: open(&source),
        splatmaps: vec![open(&asset_dir.join("splat0.png"))],
        hole_mask: Some(open(&asset_dir.join("holes.png"))),
        hole_threshold: 127,
        detail_density: Some(open(&asset_dir.join("detail.png"))),
    })
    .expect("direct import_tile");
    let written = fs::read(&result.outputs[0].output_path).expect("read output blob");
    assert_eq!(
        written, expected,
        "pipeline blob differs from direct library call"
    );
    assert_eq!(
        acacia_asset::hash_file(Path::new(&result.outputs[0].output_path)).unwrap(),
        hash_bytes(&expected)
    );

    // Companion images must land in the fingerprint inputs so edits to them
    // trigger reimport.
    for companion in ["splat0.png", "holes.png", "detail.png"] {
        let path = asset_dir.join(companion);
        assert!(
            analysis.fingerprint_inputs().contains(&path),
            "{companion} missing from analysis fingerprint inputs"
        );
    }

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Split mode: a 9x9 master with `split = 2` emits four resolution-5 tiles.
/// Tile (0, 0) is the primary output (source asset id, no fragment); the
/// rest are `tile/xX-yY.terrain-tile` subassets. Every blob must match the direct
/// `split_master_image` + `import_tile` sequence.
#[test]
fn split_sidecar_emits_primary_and_subasset_tiles() {
    let asset_dir = temp_dir("split");
    let cache_dir = temp_dir("split-cache");
    let split = 2u32;
    let resolution = 5u32;
    let master_size = split * (resolution - 1) + 1;
    let source = asset_dir.join("master.png");
    write_luma_png(&source, master_size, |x, y| ((x * 7 + y * 13) % 251) as u8);
    fs::write(
        source.with_file_name("master.png.terrainimport"),
        "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [0.0, 1.0]\nsplit = 2\n",
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let source_id = AssetId::new();
    let mut ctx = execute_request(
        source_id,
        &source,
        &cache_dir,
        &asset_dir,
        "assets/master.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&mut ctx).expect("import");
    assert_eq!(result.outputs.len(), (split * split) as usize);
    assert_eq!(result.outputs[0].asset_id, source_id);
    assert_eq!(result.outputs[0].subasset, None);

    let tiles = acacia_terrain_import::split_master_image(&open(&source), split, resolution)
        .expect("direct split");
    for (i, tile) in tiles.into_iter().enumerate() {
        let x = i as u32 % split;
        let y = i as u32 / split;
        let expected = acacia_terrain_import::import_tile(TileImportInput {
            coord: glam::UVec2::new(x, y),
            resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            height_range: (0.0, 1.0),
            tile_world_size: 4.0,
            r32_height_range: None,
            heightmap: tile,
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        })
        .expect("direct import_tile");

        let output = &result.outputs[i];
        assert_eq!(output.type_name, "TerrainTileData");
        if i > 0 {
            assert_eq!(
                output.subasset.as_deref(),
                Some(format!("tile/x{x}-y{y}.terrain-tile").as_str())
            );
        }
        let written = fs::read(&output.output_path).expect("read tile blob");
        assert_eq!(
            written, expected,
            "tile ({x}, {y}) differs from direct library call"
        );
    }

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Full pipeline round trip: a sidecar-declared heightmap converts to a
/// terrain-tile blob and a pre-encoded `.terrain-tile` file copies through
/// unchanged, both landing in the manifest with the expected hashes.
#[test]
fn full_pipeline_converts_sidecar_heightmap_and_copies_terrain_tile() {
    let asset_dir = temp_dir("pipeline");
    let cache_dir = temp_dir("pipeline-cache");
    let terrain_dir = asset_dir.join("terrain");
    fs::create_dir_all(&terrain_dir).expect("terrain dir");
    let resolution = 5u32;
    let height_png = terrain_dir.join("height.png");
    write_luma_png(&height_png, resolution, |x, y| {
        ((x * 11 + y * 3) % 241) as u8
    });
    fs::write(
        terrain_dir.join("height.png.terrainimport"),
        "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [0.0, 1.0]\n",
    )
    .expect("sidecar");
    let terrain_payload = b"pre-encoded terrain tile blob";
    fs::write(asset_dir.join("world-x0-y0.terrain-tile"), terrain_payload)
        .expect("terrain tile file");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("pipeline import");

    let expected_tile = acacia_terrain_import::import_tile(TileImportInput {
        coord: glam::UVec2::new(0, 0),
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 4.0,
        r32_height_range: None,
        heightmap: open(&height_png),
        splatmaps: Vec::new(),
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    })
    .expect("direct import_tile");
    let height_id = pipeline
        .registry()
        .lookup_by_path("assets/terrain/height.png")
        .expect("heightmap registry entry")
        .id();
    let height_entry = pipeline
        .manifest()
        .output_for_profile(height_id, &pipeline.target().cache_key())
        .expect("heightmap manifest");
    assert_eq!(height_entry.output_hash, hash_bytes(&expected_tile));

    let terrain_id = pipeline
        .registry()
        .lookup_by_path("assets/world-x0-y0.terrain-tile")
        .expect("terrain tile registry entry")
        .id();
    let terrain_entry = pipeline
        .manifest()
        .output_for_profile(terrain_id, &pipeline.target().cache_key())
        .expect("terrain manifest");
    assert_eq!(terrain_entry.output_hash, hash_bytes(terrain_payload));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// A sidecar setting only one of `r32_min_height` / `r32_max_height` must
/// fail the import instead of silently dropping the partial pair (the two
/// fields are all-or-nothing, matching the `acacia-terrain-import` CLI's
/// `--r32-min-height` / `--r32-max-height` validation).
#[test]
fn partial_r32_height_range_sidecar_fails_import() {
    let asset_dir = temp_dir("r32-partial");
    let cache_dir = temp_dir("r32-partial-cache");
    let resolution = 5u32;
    for (case, sidecar_body) in [
        (
            "only-min",
            "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [-10.0, 90.0]\nformat = \"r32_float\"\nr32_min_height = -10.0\n",
        ),
        (
            "only-max",
            "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [-10.0, 90.0]\nformat = \"r32_float\"\nr32_max_height = 90.0\n",
        ),
    ] {
        let source = asset_dir.join(format!("height-{case}.png"));
        write_luma_png(&source, resolution, |x, y| ((x + y * 5) * 9) as u8);
        fs::write(
            source.with_file_name(format!("height-{case}.png.terrainimport")),
            sidecar_body,
        )
        .expect("sidecar");

        let importer = ImageImporter::default();
        let source_registry_path =
            format!("assets/height-{case}.png");
        let mut ctx = execute_request(
            AssetId::new(),
            &source,
            &cache_dir,
            &asset_dir,
            &source_registry_path,
            ImportTarget::default(),
        );
        let err = match importer.execute(&mut ctx) {
            Err(err) => err,
            Ok(_) => panic!("{case} sidecar must fail to import"),
        };
        let message = err.to_string();
        assert!(
            message.contains("--r32-min-height and --r32-max-height must be finite with max >= min"),
            "{case}: unexpected message: {message}"
        );
    }

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Re-running the pipeline with unchanged heightmap + sidecar + companions
/// must not redo work. Guards the `analyze` pre-resolution rule:
/// without pre-declaring the companion images, the pre-flight fingerprint
/// would never match the manifest entry and every run would reimport.
#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("noop");
    let cache_dir = temp_dir("noop-cache");
    let resolution = 5u32;
    write_luma_png(&asset_dir.join("height.png"), resolution, |x, _| {
        (x * 17) as u8
    });
    write_rgba_png(&asset_dir.join("splat0.png"), resolution, [0, 128, 0, 255]);
    fs::write(
        asset_dir.join("height.png.terrainimport"),
        "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [0.0, 1.0]\nsplatmaps = [\"splat0.png\"]\n",
    )
    .expect("sidecar");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let stale = pipeline.stale_assets().expect("stale check");
    assert!(stale.is_empty(), "no assets should be stale: {stale:?}");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Editing the `.terrainimport` sidecar must change the composite input
/// fingerprint and trigger reimport.
#[test]
fn editing_terrain_sidecar_triggers_reimport() {
    let asset_dir = temp_dir("sidecar-edit");
    let cache_dir = temp_dir("sidecar-edit-cache");
    let resolution = 5u32;
    write_luma_png(&asset_dir.join("height.png"), resolution, |_, y| {
        (y * 31) as u8
    });
    let sidecar = asset_dir.join("height.png.terrainimport");
    fs::write(
        &sidecar,
        "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [0.0, 1.0]\n",
    )
    .expect("sidecar v1");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let fp_before = pipeline
        .manifest()
        .get_for_profile("assets/height.png", &pipeline.target().cache_key())
        .expect("manifest entry")
        .input_fingerprint
        .clone();

    fs::write(
        &sidecar,
        "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [0.0, 1.0]\ntile_x = 1\ntile_y = 2\n",
    )
    .expect("updated sidecar");
    pipeline.import_all().expect("second run");
    let fp_after = pipeline
        .manifest()
        .get_for_profile("assets/height.png", &pipeline.target().cache_key())
        .expect("manifest entry")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_before, fp_after,
        "sidecar edit should change fingerprint"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
