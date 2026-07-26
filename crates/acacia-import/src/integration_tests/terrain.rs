#![cfg(all(feature = "acacia-terrain", feature = "import-worker-fixtures"))]

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetKey, ImportTarget, ImporterSettingValue, ImporterSettings, ProjectImportStore,
};

use crate::{ArtifactChangeKind, ImportOutcome, ProjectImportService};

fn image_settings(
    import_service: &ProjectImportService,
    split: i64,
    splatmaps: &[&str],
    holes: &str,
    detail_density: &str,
) -> ImporterSettings {
    let defaults = import_service
        .catalog_snapshot()
        .expect("read importer catalog")
        .default_binding_for_source(Path::new("height.png"))
        .expect("image importer in worker catalog")
        .settings()
        .clone();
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

fn terrain_service(project_root: &Path) -> ProjectImportService {
    super::fixture_import_service(
        project_root,
        ImportTarget::default(),
        &["acacia-render", "acacia-terrain"],
    )
}

fn import_terrain(
    import_service: &ProjectImportService,
    source: &Path,
    settings: ImporterSettings,
) -> ImportOutcome {
    let mut transaction = import_service.begin().expect("begin terrain import");
    transaction
        .configure_importer_settings(source, settings)
        .expect("configure terrain image");
    let outcome = transaction.import_file(source).expect("import terrain");
    transaction.commit().expect("publish terrain import");
    outcome
}

#[test]
fn terrain_asset_kind_bakes_the_configured_tile() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 1, &[], "", "");

    let outcome = import_terrain(&import_service, &source, settings);
    let output = outcome
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.is_none())
        .expect("primary terrain output");
    let bytes = fs::read(&output.output_path).expect("read terrain output");

    assert_eq!(output.type_name, "TerrainTileData");
    assert_eq!(&bytes[..8], b"ACACTILE");
}

#[test]
fn terrain_analysis_declares_configured_companions() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    for name in ["splat.png", "holes.png", "detail.png"] {
        write_heightmap(&asset_dir.join(name), 5);
    }
    let target = ImportTarget::default();
    let import_service = terrain_service(project.path());
    let settings = image_settings(
        &import_service,
        1,
        &["splat.png"],
        "holes.png",
        "detail.png",
    );

    import_terrain(&import_service, &source, settings);

    let store = ProjectImportStore::open(project.path()).expect("open project import store");
    let manifest = store.manifest(&target).expect("terrain target manifest");
    let source_key = AssetKey::project("assets/height.png").unwrap();
    let record = manifest.get(&source_key).expect("terrain import record");
    let inputs = record
        .action
        .source_inputs()
        .iter()
        .map(|input| input.source_key().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        inputs,
        [
            "project://assets/detail.png",
            "project://assets/holes.png",
            "project://assets/splat.png",
        ]
    );
}

#[test]
fn split_setting_emits_one_primary_and_three_subassets() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 9);
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 2, &[], "", "");

    let outcome = import_terrain(&import_service, &source, settings);

    assert_eq!(outcome.artifacts.len(), 4);
    assert_eq!(
        outcome
            .artifacts
            .iter()
            .filter(|output| output.subasset.is_none())
            .count(),
        1
    );
    assert_eq!(
        outcome
            .artifacts
            .iter()
            .filter_map(|output| output.subasset.as_deref())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "tile/x3-y3.terrain-tile",
            "tile/x2-y4.terrain-tile",
            "tile/x3-y4.terrain-tile",
        ])
    );
    let coordinates = outcome
        .artifacts
        .iter()
        .map(|output| {
            let bytes = fs::read(&output.output_path).expect("read split tile");
            acacia_terrain::tile_loader::decode_tile(&bytes)
                .expect("decode split tile")
                .coord
                .to_array()
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(
        coordinates,
        BTreeSet::from([[2, 3], [3, 3], [2, 4], [3, 4]])
    );
}

#[test]
fn editing_terrain_settings_marks_the_asset_stale_and_reimports_it() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    let import_service = terrain_service(project.path());
    let initial_settings = image_settings(&import_service, 1, &[], "", "");

    let initial = import_terrain(&import_service, &source, initial_settings);
    assert!(initial.executed);
    let initial_object = initial
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.is_none())
        .expect("initial primary terrain output")
        .object_sha256
        .clone();

    let mut changed_values = image_settings(&import_service, 1, &[], "", "")
        .values()
        .clone();
    let changed_terrain = changed_values
        .get_mut("terrain")
        .and_then(ImporterSettingValue::as_table_mut)
        .expect("changed terrain settings table");
    changed_terrain.insert(
        "tile_world_size".to_string(),
        ImporterSettingValue::Float(8.0),
    );
    let changed_settings =
        ImporterSettings::new(changed_values).expect("valid changed terrain settings");
    let configured_id = import_service
        .configure_importer_settings(&source, changed_settings)
        .expect("configure changed terrain settings");
    assert_eq!(configured_id, initial.asset_id);
    assert_eq!(
        import_service
            .stale_assets()
            .expect("settings change stale check"),
        [initial.asset_id]
    );

    let outcomes = import_service
        .import_all()
        .expect("reimport changed terrain settings");
    assert_eq!(outcomes.len(), 1);
    let changed = &outcomes[0];
    assert_eq!(changed.asset_id, initial.asset_id);
    assert!(changed.executed);
    let changed_object = changed
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.is_none())
        .expect("changed primary terrain output")
        .object_sha256
        .clone();
    assert_ne!(changed_object, initial_object);
    assert!(
        import_service
            .stale_assets()
            .expect("post-reimport stale check")
            .is_empty(),
        "the changed settings must be fully published"
    );
}

#[test]
fn unchanged_terrain_reimport_is_a_stable_skip() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 1, &[], "", "");

    let initial = import_terrain(&import_service, &source, settings);
    assert!(initial.executed);
    let initial_artifacts = initial.artifacts.clone();
    assert!(import_service
        .stale_assets()
        .expect("initial terrain stale check")
        .is_empty());

    let outcomes = import_service
        .import_all()
        .expect("unchanged terrain reimport");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].asset_id, initial.asset_id);
    assert!(outcomes[0].is_skipped());
    assert_eq!(outcomes[0].artifacts.len(), initial_artifacts.len());
    for (skipped, initial) in outcomes[0].artifacts.iter().zip(initial_artifacts) {
        assert_eq!(skipped.kind, ArtifactChangeKind::Unchanged);
        assert_eq!(skipped.asset_id, initial.asset_id);
        assert_eq!(skipped.subasset, initial.subasset);
        assert_eq!(skipped.type_name, initial.type_name);
        assert_eq!(skipped.output_path, initial.output_path);
        assert_eq!(skipped.object_sha256, initial.object_sha256);
        assert_eq!(skipped.dependencies, initial.dependencies);
    }
    assert!(import_service
        .stale_assets()
        .expect("unchanged terrain stale check")
        .is_empty());
}
