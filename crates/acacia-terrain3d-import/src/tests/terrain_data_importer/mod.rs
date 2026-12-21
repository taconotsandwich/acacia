use super::*;
use acacia_asset::{ImportExecuteRequest, Importer};
use acacia_core::AssetId;

fn make_ctx(cache_dir: &Path, source: &Path, settings: acacia_asset::ImporterSettings) -> ImportExecuteRequest {
    acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        settings,
    )
}

fn settings(format: HeightmapFormat, split: u32) -> TerrainImageSettings {
    TerrainImageSettings {
        resolution: 5,
        tile_world_size: 4.0,
        height_range: [-10.0, 90.0],
        format,
        r32_height_range: [-10.0, 90.0],
        tile_coordinates: [2, 3],
        splatmaps: Vec::new(),
        holes: String::new(),
        hole_threshold: 127,
        detail_density: String::new(),
        split,
    }
}

fn write_heightmap_png(path: &Path) {
    let img: image::GrayImage = image::ImageBuffer::from_fn(5, 5, |x, y| image::Luma([((x + y * 5) % 256) as u8]));
    image::DynamicImage::ImageLuma8(img)
        .save(path)
        .expect("write heightmap png");
}

#[test]
fn complete_settings_drive_r32_import() {
    let asset_dir = tempfile::tempdir().unwrap();
    let cache_dir = tempfile::tempdir().unwrap();
    let source = asset_dir.path().join("height.png");
    write_heightmap_png(&source);
    let terrain = settings(HeightmapFormat::R32Float, 1);
    let ctx = make_ctx(
        cache_dir.path(),
        &source,
        acacia_rendering_import::ImageImporter::default()
            .settings_schema()
            .defaults(),
    );

    let result = import_terrain_source_image(&ctx, &terrain).expect("import terrain");
    let written = fs::read(&result.outputs[0].output_path).expect("read output blob");
    let expected = crate::tile_import::import_tile(crate::tile_import::TileImportInput {
        coord: glam::UVec2::new(2, 3),
        resolution: 5,
        heightmap_format: HeightmapFormat::R32Float,
        height_range: (-10.0, 90.0),
        tile_world_size: 4.0,
        r32_height_range: Some((-10.0, 90.0)),
        heightmap: image::open(&source).expect("reopen heightmap"),
        splatmaps: Vec::new(),
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    })
    .expect("direct import");

    assert_eq!(written, expected);
}

#[test]
fn terrain_tile_files_are_typed_for_runtime_loader() {
    let asset_dir = tempfile::tempdir().unwrap();
    let cache_dir = tempfile::tempdir().unwrap();
    let source = asset_dir.path().join("world-x0-y0.terrain-tile");
    fs::write(&source, b"payload").expect("write source");
    let ctx = make_ctx(cache_dir.path(), &source, acacia_asset::ImporterSettings::empty());
    let result = TerrainTileImporter.execute(&ctx, &mut ()).expect("import");
    assert_eq!(result.outputs[0].type_name, "acacia.terrain.tiledata");
}

#[test]
fn changing_tile_world_size_rebuilds_decoded_normal_map() {
    let asset_dir = tempfile::tempdir().unwrap();
    let cache_dir = tempfile::tempdir().unwrap();
    let source = asset_dir.path().join("height.png");
    write_heightmap_png(&source);

    let defaults = acacia_rendering_import::ImageImporter::default()
        .settings_schema()
        .defaults();
    let mut one = settings(HeightmapFormat::R32Float, 1);
    one.tile_world_size = 1.0;
    let first_ctx = make_ctx(cache_dir.path(), &source, defaults.clone());
    let first_out = import_terrain_source_image(&first_ctx, &one).expect("import size 1");
    let first_tile = acacia_terrain::tile_loader::payload::decode_tile(
        &fs::read(&first_out.outputs[0].output_path).expect("read first tile"),
    )
    .expect("decode first tile");

    let mut eight = settings(HeightmapFormat::R32Float, 1);
    eight.tile_world_size = 8.0;
    let second_ctx = make_ctx(cache_dir.path(), &source, defaults);
    let second_out = import_terrain_source_image(&second_ctx, &eight).expect("import size 8");
    let second_tile = acacia_terrain::tile_loader::payload::decode_tile(
        &fs::read(&second_out.outputs[0].output_path).expect("read second tile"),
    )
    .expect("decode second tile");

    use acacia_terrain::engine::terrain3d::{terrain_tile_data_heightmap, terrain_tile_data_normal_map};
    assert_eq!(
        terrain_tile_data_heightmap(&first_tile),
        terrain_tile_data_heightmap(&second_tile)
    );
    assert_ne!(
        terrain_tile_data_normal_map(&first_tile),
        terrain_tile_data_normal_map(&second_tile),
        "tile_world_size change must recompute normal map slopes"
    );
}
