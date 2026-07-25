#![cfg(all(feature = "acacia-terrain", feature = "import-worker-fixtures"))]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetKey, ImportAnalyzeRequest, ImportExecuteRequest, ImportManifest, ImportTarget,
    ImporterSettingValue, ImporterSettings,
};
use acacia_core::AssetId;
use acacia_import::ImporterRegistry;

mod support;

fn image_settings(
    registry: &ImporterRegistry,
    split: i64,
    splatmaps: &[&str],
    holes: &str,
    detail_density: &str,
) -> ImporterSettings {
    let defaults = registry
        .resolve_by_id("image")
        .expect("image importer in worker catalog")
        .settings_schema()
        .defaults();
    let mut root = defaults.values().clone();
    root.insert(
        "asset_kind".to_string(),
        ImporterSettingValue::String("terrain".to_string()),
    );
    let terrain = root
        .get_mut("terrain")
        .and_then(ImporterSettingValue::as_table_mut)
        .expect("terrain settings table");
    terrain.insert("resolution".to_string(), ImporterSettingValue::Integer(5));
    terrain.insert(
        "tile_world_size".to_string(),
        ImporterSettingValue::Float(4.0),
    );
    terrain.insert(
        "height_range".to_string(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Float(-10.0),
            ImporterSettingValue::Float(90.0),
        ]),
    );
    terrain.insert(
        "format".to_string(),
        ImporterSettingValue::String("r32_float".to_string()),
    );
    terrain.insert(
        "r32_height_range".to_string(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Float(-10.0),
            ImporterSettingValue::Float(90.0),
        ]),
    );
    terrain.insert(
        "tile_coordinates".to_string(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Integer(2),
            ImporterSettingValue::Integer(3),
        ]),
    );
    terrain.insert(
        "splatmaps".to_string(),
        ImporterSettingValue::Array(
            splatmaps
                .iter()
                .map(|path| ImporterSettingValue::String((*path).to_string()))
                .collect(),
        ),
    );
    terrain.insert(
        "holes".to_string(),
        ImporterSettingValue::String(holes.to_string()),
    );
    terrain.insert(
        "detail_density".to_string(),
        ImporterSettingValue::String(detail_density.to_string()),
    );
    terrain.insert("split".to_string(), ImporterSettingValue::Integer(split));
    ImporterSettings::new(root).expect("valid terrain image settings")
}

fn write_heightmap(path: &Path, resolution: u32) {
    let image: image::GrayImage = image::ImageBuffer::from_fn(resolution, resolution, |x, y| {
        image::Luma([((x + y * resolution) % 256) as u8])
    });
    image::DynamicImage::ImageLuma8(image)
        .save(path)
        .expect("write heightmap");
}

fn analyze_request(
    source: &Path,
    asset_dir: &Path,
    settings: ImporterSettings,
) -> ImportAnalyzeRequest {
    let asset_id = AssetId::new();
    let source_key = AssetKey::project("assets/height.png").unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_dir.to_string_lossy(),
        settings,
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap()
}

fn execute_request(
    registry: &ImporterRegistry,
    source: &Path,
    output_dir: &Path,
    asset_dir: &Path,
    settings: ImporterSettings,
) -> ImportExecuteRequest {
    let source = source.canonicalize().expect("canonical terrain source");
    let asset_dir = asset_dir.canonicalize().expect("canonical asset root");
    let analyze_request = analyze_request(&source, &asset_dir, settings);
    let manifest = ImportManifest::new(analyze_request.target().clone());
    let action = registry
        .materialize_action("image", &analyze_request, &manifest)
        .expect("materialize terrain action");
    ImportExecuteRequest::new(
        action,
        analyze_request.source_path(),
        output_dir.to_string_lossy(),
        analyze_request.asset_root(),
    )
    .unwrap()
}

fn image_registry() -> ImporterRegistry {
    support::importer_registry(
        ImportTarget::default(),
        &["acacia-render", "acacia-terrain"],
    )
}

#[test]
fn terrain_asset_kind_bakes_the_configured_tile() {
    let asset_dir = tempfile::tempdir().unwrap();
    let cache_dir = tempfile::tempdir().unwrap();
    let source = asset_dir.path().join("height.png");
    write_heightmap(&source, 5);
    let registry = image_registry();
    let request = execute_request(
        &registry,
        &source,
        cache_dir.path(),
        asset_dir.path(),
        image_settings(&registry, 1, &[], "", ""),
    );

    let result = registry.execute("image", &request).expect("terrain import");
    let bytes = fs::read(&result.outputs[0].output_path).expect("read terrain output");

    assert_eq!(result.outputs[0].type_name, "TerrainTileData");
    assert_eq!(&bytes[..8], b"ACACTILE");
}

#[test]
fn terrain_analysis_declares_configured_companions() {
    let asset_dir = tempfile::tempdir().unwrap();
    let source = asset_dir.path().join("height.png");
    let registry = image_registry();
    let request = analyze_request(
        &source,
        asset_dir.path(),
        image_settings(&registry, 1, &["splat.png"], "holes.png", "detail.png"),
    );
    let analysis = registry
        .analyze("image", &request)
        .expect("terrain analysis");

    assert_eq!(
        analysis.source_inputs(),
        &[
            asset_dir.path().join("detail.png"),
            asset_dir.path().join("holes.png"),
            asset_dir.path().join("splat.png"),
        ]
    );
}

#[test]
fn split_setting_emits_one_primary_and_three_subassets() {
    let asset_dir = tempfile::tempdir().unwrap();
    let cache_dir = tempfile::tempdir().unwrap();
    let source = asset_dir.path().join("height.png");
    write_heightmap(&source, 9);
    let registry = image_registry();
    let request = execute_request(
        &registry,
        &source,
        cache_dir.path(),
        asset_dir.path(),
        image_settings(&registry, 2, &[], "", ""),
    );

    let result = registry
        .execute("image", &request)
        .expect("split terrain import");

    assert_eq!(result.outputs.len(), 4);
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.subasset.is_none())
            .count(),
        1
    );
    assert_eq!(
        result
            .outputs
            .iter()
            .filter_map(|output| output.subasset.as_deref())
            .collect::<Vec<_>>(),
        [
            "tile/x3-y3.terrain-tile",
            "tile/x2-y4.terrain-tile",
            "tile/x3-y4.terrain-tile",
        ]
    );
    let coordinates = result
        .outputs
        .iter()
        .map(|output| {
            let bytes = fs::read(&output.output_path).expect("read split tile");
            acacia_terrain::tile_loader::decode_tile(&bytes)
                .expect("decode split tile")
                .coord
                .to_array()
        })
        .collect::<Vec<_>>();
    assert_eq!(coordinates, [[2, 3], [3, 3], [2, 4], [3, 4]]);
}
