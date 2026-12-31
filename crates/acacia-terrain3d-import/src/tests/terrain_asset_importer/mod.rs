use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportTarget, Importer, ImporterMetadata, ImporterSettings, ImporterSettingsSchema,
};
use acacia_core::{AssetId, HeightmapFormat};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_terrain::TerrainDataLoader;
use acacia_terrain::engine::terrain3d as te;
use glam::UVec2;

use super::*;

struct Harness;

impl Importer for Harness {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new("acaciadata", "test-alg", "acacia-core", ["acaciadata"])
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let text = fs::read_to_string(request.source_path())?;
        let source = AcaciaDataSource::parse(request.source_path(), &text)?;
        TerrainDataImporter.analyze(request, source)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let text = fs::read_to_string(ctx.source_path())?;
        let source = AcaciaDataSource::parse(ctx.source_path(), &text)?;
        TerrainDataImporter.execute(ctx, source)
    }
}

fn run_import(
    toml_text: &str,
    extra_assets: &[(&str, AssetId)],
) -> Result<(ImportAnalysis, ImportResult, tempfile::TempDir), AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("world.acaciadata");
    fs::write(&source, toml_text).unwrap();
    let id = AssetId::new();
    let key = AssetKey::project("assets/world.acaciadata").unwrap();
    let mut map = BTreeMap::from([(key.clone(), id)]);
    for (asset_key, asset_id) in extra_assets {
        map.insert(AssetKey::parse(*asset_key).unwrap(), *asset_id);
    }
    let analyze_req = ImportAnalyzeRequest::new(
        id,
        key,
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        map,
    )
    .unwrap();
    let analysis = Harness.analyze(&analyze_req)?;
    let out_dir = root.join("cache");
    let exec_req = acacia_import_test_support::test_execute_request(&Harness, &analyze_req, &analysis, &out_dir);
    let result = Harness.execute(&exec_req, &mut ())?;
    exec_req.validate_result(&result).unwrap();
    Ok((analysis, result, dir))
}

#[test]
fn round_trips_terrain_data_and_keeps_tiles_out_of_runtime_dependencies() {
    let albedo_id = AssetId::new();
    let normal_id = AssetId::new();
    let tile_00_id = AssetId::new();
    let tile_10_id = AssetId::new();
    let toml_text = format!(
        r#"
type = "acacia.terrain.terraindata"

[terrain]
grid_size = [2, 2]
tile_world_size = 64.0
height_range = [-100.0, 100.0]
heightmap_resolution = 65
heightmap_format = "r16_unorm"
splatmap_resolution = 65
collision_resolution = 0

[physics]
friction = 0.8
restitution = 0.1

[physics.collision_filter]
membership = 7
mask = 15

[[layers]]
name = "Grass"
albedo = "project://assets/textures/grass_albedo.png"
normal = "{normal_id}"
roughness = 0.75
tiling = [4.0, 4.0]
height_scale = 0.25

[[tiles]]
coord = [0, 0]
tile = "project://assets/terrains/world-x0-y0.terrain-tile"

[[tiles]]
coord = [1, 0]
tile = "{tile_10_id}"
"#
    );

    let (analysis, result, _dir) = run_import(
        &toml_text,
        &[
            ("project://assets/textures/grass_albedo.png", albedo_id),
            ("project://assets/textures/grass_normal.png", normal_id),
            ("project://assets/terrains/world-x0-y0.terrain-tile", tile_00_id),
            ("project://assets/terrains/world-x1-y0.terrain-tile", tile_10_id),
        ],
    )
    .expect("import TerrainData");

    // Analysis tracks both layer textures and tile assets so missing files
    // fail import and reverse-dependency queries see every listed tile.
    let analyzed_deps = analysis.asset_dependencies();
    assert!(analyzed_deps.contains(&albedo_id));
    assert!(analyzed_deps.contains(&normal_id));
    assert!(analyzed_deps.contains(&tile_00_id));
    assert!(analyzed_deps.contains(&tile_10_id));

    // Output dependencies carry ONLY layer textures so loading TerrainData
    // never eagerly loads its streamed tiles.
    assert_eq!(result.outputs.len(), 1);
    let output = &result.outputs[0];
    assert_eq!(output.type_name, "acacia.terrain.terraindata");
    let mut expected_deps = vec![albedo_id, normal_id];
    expected_deps.sort_by_key(AssetId::value);
    assert_eq!(output.dependencies, expected_deps);

    let baked = fs::read(&output.output_path).expect("read baked TerrainData");
    let mut ctx = LoadContext::new(output.asset_id);
    let loaded = TerrainDataLoader
        .load(&baked, &mut ctx)
        .expect("load baked TerrainData");

    assert_eq!(te::terrain_data_grid_size(&loaded), UVec2::new(2, 2));
    assert_eq!(te::terrain_data_tile_world_size(&loaded), 64.0);
    assert_eq!(te::terrain_data_height_range(&loaded), (-100.0, 100.0));
    assert_eq!(te::terrain_data_heightmap_resolution(&loaded), 65);
    assert_eq!(te::terrain_data_heightmap_format(&loaded), HeightmapFormat::R16Unorm);
    assert_eq!(te::terrain_data_splatmap_resolution(&loaded), 65);
    assert!((te::terrain_data_friction(&loaded) - 0.8).abs() < 1e-6);
    assert!((te::terrain_data_restitution(&loaded) - 0.1).abs() < 1e-6);
    assert_eq!(te::terrain_data_tile_id(&loaded, UVec2::new(0, 0)), Some(tile_00_id));
    assert_eq!(te::terrain_data_tile_id(&loaded, UVec2::new(1, 0)), Some(tile_10_id));
    assert_eq!(te::terrain_data_tile_id(&loaded, UVec2::new(1, 1)), None);
    let layers = te::terrain_data_layers(&loaded);
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].albedo.id(), albedo_id);
    assert_eq!(layers[0].normal.as_ref().map(|h| h.id()), Some(normal_id));
    // Layer texture dependencies travel via role-filtered output.dependencies
    // (CatalogEntry::dependencies), leaving LoadContext::dependencies empty so
    // dedicated servers drop acacia.image.texture cleanly.
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn rejects_invalid_tile_entries_and_missing_references() {
    let base = |tiles_section: &str| {
        format!(
            r#"
type = "acacia.terrain.terraindata"
layers = []

[terrain]
grid_size = [2, 2]
tile_world_size = 64.0
height_range = [0.0, 100.0]
heightmap_resolution = 65
heightmap_format = "r16_unorm"
splatmap_resolution = 65
collision_resolution = 0

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295

{tiles_section}
"#
        )
    };

    let tile_id = AssetId::new();
    let assets = [("project://assets/tile.terrain-tile", tile_id)];

    // Missing reference.
    let err = run_import(
        &base("[[tiles]]\ncoord = [0, 0]\ntile = \"project://assets/missing.terrain-tile\""),
        &assets,
    )
    .expect_err("missing tile reference must fail");
    assert!(err.to_string().contains("tiles[0].tile"), "{err}");

    // Nil UUID.
    let err = run_import(
        &base(&format!("[[tiles]]\ncoord = [0, 0]\ntile = \"{}\"", AssetId::NIL)),
        &assets,
    )
    .expect_err("nil tile id must fail");
    assert!(err.to_string().contains("nil"), "{err}");

    // Out of bounds coordinate.
    let err = run_import(
        &base(&format!("[[tiles]]\ncoord = [2, 0]\ntile = \"{tile_id}\"")),
        &assets,
    )
    .expect_err("out-of-bounds coord must fail");
    assert!(err.to_string().contains("outside grid_size"), "{err}");

    // Duplicate coordinate.
    let err = run_import(
        &base(&format!(
            "[[tiles]]\ncoord = [1, 1]\ntile = \"{tile_id}\"\n[[tiles]]\ncoord = [1, 1]\ntile = \"{tile_id}\""
        )),
        &assets,
    )
    .expect_err("duplicate coord must fail");
    assert!(err.to_string().contains("duplicate"), "{err}");
}

#[test]
fn unavailable_typed_data_rejects_when_package_is_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("world.acaciadata");
    fs::write(
        &source,
        r#"
type = "acacia.terrain.terraindata"
layers = []
tiles = []

[terrain]
grid_size = [1, 1]
tile_world_size = 64.0
height_range = [0.0, 100.0]
heightmap_resolution = 65
heightmap_format = "r16_unorm"
splatmap_resolution = 65
collision_resolution = 0

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295
"#,
    )
    .unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        ImporterSettings::empty(),
    );
    let source_path = source.to_string_lossy().into_owned();
    let source_text = fs::read_to_string(&source).unwrap();
    let parsed = AcaciaDataSource::parse(&source_path, &source_text).unwrap();
    let err = UnavailableTypedData {
        type_name: TERRAIN_DATA_TYPE_NAME,
        package: "acacia-terrain3d",
    }
    .execute(&context, parsed)
    .expect_err("disabled package must reject TerrainData");
    assert!(
        err.to_string().contains("requires engine package acacia-terrain3d"),
        "{err}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}
