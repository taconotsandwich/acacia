use std::{collections::BTreeMap, fs, path::Path};

use acacia_asset::{
    hash_file, AssetKey, ImportTarget, ImporterSettingValue, ImporterSettings, ProjectImportStore,
    Sha256Digest,
};
use acacia_core::AssetId;
use acacia_import::{ArtifactChange, ArtifactChangeKind, ImportOutcome, ProjectImportService};

use super::support::{worker_service, write_terrain_heightmap, TestDirectory};

const TERRAIN_KEY: &str = "project://assets/reviewed-height.png";
const RESOLUTION: u32 = 5;

#[test]
fn terrain_setting_change_preserves_identity_and_changes_semantic_output() {
    let project = TestDirectory::project("terrain-settings", &["acacia-render", "acacia-terrain"]);
    let source = project.assets().join("reviewed-height.png");
    write_terrain_heightmap(&source);
    let service = worker_service(project.path());

    let initial = import_terrain(&service, &source, terrain_settings(&service, 1.0));
    assert!(initial.executed);
    assert_single_tile_projection(&initial);
    assert_artifact_digests_are_real(&initial);
    let initial_record = record_projection(project.path());
    assert_eq!(initial_record.asset_id, initial.asset_id);
    assert_eq!(initial_record.tile_world_size_bits, 1.0f64.to_bits());
    let initial_tile = decoded_primary_tile(project.path(), initial.asset_id);
    assert_eq!(
        initial_tile.normal_map,
        independent_r32_normals(&initial_tile.heightmap, RESOLUTION, 1.0)
    );

    let configured_id = service
        .configure_importer_settings(&source, terrain_settings(&service, 8.0))
        .expect("configure changed terrain setting");
    assert_eq!(configured_id, initial.asset_id);
    assert_eq!(
        service
            .stale_assets()
            .expect("read changed-setting stale set"),
        [initial.asset_id]
    );

    let outcomes = service
        .import_all()
        .expect("reimport terrain after settings change");
    assert_eq!(outcomes.len(), 1);
    let changed = &outcomes[0];
    assert_eq!(changed.asset_id, initial.asset_id);
    assert!(changed.executed);
    assert_single_tile_projection(changed);
    let changed_record = record_projection(project.path());
    assert_eq!(changed_record.asset_id, initial.asset_id);
    assert_eq!(changed_record.tile_world_size_bits, 8.0f64.to_bits());
    assert_ne!(changed_record.action_sha256, initial_record.action_sha256);
    assert_ne!(changed_record.object_sha256, initial_record.object_sha256);

    let changed_tile = decoded_primary_tile(project.path(), changed.asset_id);
    assert_eq!(
        changed_tile.normal_map,
        independent_r32_normals(&changed_tile.heightmap, RESOLUTION, 8.0),
        "the decoded output normal field must independently project tile_world_size = 8"
    );
    assert_ne!(changed_tile.normal_map, initial_tile.normal_map);
    assert!(
        service
            .stale_assets()
            .expect("read post-reimport stale set")
            .is_empty(),
        "the changed action is current after publication"
    );
    assert_artifact_digests_are_real(changed);
    service.finish();
}

#[test]
fn unchanged_terrain_reimport_is_skipped_with_identical_artifact_digests() {
    let project = TestDirectory::project("terrain-noop", &["acacia-render", "acacia-terrain"]);
    let source = project.assets().join("reviewed-height.png");
    write_terrain_heightmap(&source);
    let service = worker_service(project.path());

    let initial = import_terrain(&service, &source, terrain_settings(&service, 1.0));
    assert!(initial.executed);
    assert_single_tile_projection(&initial);
    assert_artifact_digests_are_real(&initial);
    let initial_artifacts = artifact_projection(&initial.artifacts);
    assert!(service
        .stale_assets()
        .expect("read initial stale set")
        .is_empty());
    let initial_store =
        ProjectImportStore::open(project.path()).expect("open initial terrain import store");
    let initial_generation = initial_store
        .generation_sha256()
        .cloned()
        .expect("initial terrain import publishes one exact generation");
    let head_path = initial_store.head_path();
    let initial_head = fs::read(&head_path).expect("read initial project import HEAD");

    let outcomes = service.import_all().expect("run unchanged terrain import");
    assert_eq!(outcomes.len(), 1);
    let skipped = &outcomes[0];
    assert_eq!(skipped.asset_id, initial.asset_id);
    assert!(
        skipped.is_skipped(),
        "Skipped is the real import result, not a skipped test"
    );
    assert_single_tile_projection(skipped);
    assert!(skipped
        .artifacts
        .iter()
        .all(|artifact| artifact.kind == ArtifactChangeKind::Unchanged));
    assert_eq!(
        artifact_projection(&skipped.artifacts),
        initial_artifacts,
        "every artifact identity, dependency, and object digest remains exact"
    );
    assert_eq!(
        skipped.changed_asset_ids().collect::<Vec<_>>(),
        [],
        "the public outcome exposes no changed asset identity"
    );
    assert!(service
        .stale_assets()
        .expect("read no-op stale set")
        .is_empty());
    let current_store =
        ProjectImportStore::open(project.path()).expect("open no-op terrain import store");
    assert_eq!(
        current_store.generation_sha256(),
        Some(&initial_generation),
        "the no-op retains the exact registry and manifest generation"
    );
    assert_eq!(
        fs::read(&head_path).expect("read no-op project import HEAD"),
        initial_head,
        "the public project-import HEAD bytes remain exact"
    );
    assert_artifact_digests_are_real(skipped);
    service.finish();
}

fn terrain_settings(service: &ProjectImportService, tile_world_size: f64) -> ImporterSettings {
    let defaults = service
        .catalog_snapshot()
        .expect("read terrain worker catalog")
        .default_binding_for_source(Path::new("height.png"))
        .expect("image importer in reviewed worker catalog")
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
    terrain.insert(
        "resolution".to_string(),
        ImporterSettingValue::Integer(i64::from(RESOLUTION)),
    );
    terrain.insert(
        "tile_world_size".to_string(),
        ImporterSettingValue::Float(tile_world_size),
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
        ImporterSettingValue::Array(Vec::new()),
    );
    terrain.insert(
        "holes".to_string(),
        ImporterSettingValue::String(String::new()),
    );
    terrain.insert(
        "detail_density".to_string(),
        ImporterSettingValue::String(String::new()),
    );
    terrain.insert("split".to_string(), ImporterSettingValue::Integer(1));
    ImporterSettings::new(root).expect("reviewed terrain settings")
}

fn import_terrain(
    service: &ProjectImportService,
    source: &Path,
    settings: ImporterSettings,
) -> ImportOutcome {
    let mut transaction = service.begin().expect("begin reviewed terrain import");
    transaction
        .configure_importer_settings(source, settings)
        .expect("configure reviewed terrain import");
    let outcome = transaction
        .import_file(source)
        .expect("execute reviewed terrain import");
    transaction
        .commit()
        .expect("publish reviewed terrain import");
    outcome
}

struct RecordProjection {
    asset_id: AssetId,
    action_sha256: Sha256Digest,
    object_sha256: Sha256Digest,
    tile_world_size_bits: u64,
}

fn record_projection(project: &Path) -> RecordProjection {
    let store = ProjectImportStore::open(project).expect("open terrain import store");
    let manifest = store
        .manifest(&ImportTarget::default())
        .expect("terrain target manifest");
    let key = AssetKey::parse(TERRAIN_KEY).expect("reviewed terrain key");
    let record = manifest.get(&key).expect("reviewed terrain record");
    let primary = record
        .outputs
        .iter()
        .find(|output| output.subasset.is_none())
        .expect("primary terrain output");
    let tile_world_size = record
        .action
        .settings()
        .get("terrain")
        .and_then(ImporterSettingValue::as_table)
        .and_then(|terrain| terrain.get("tile_world_size"))
        .and_then(ImporterSettingValue::as_float)
        .expect("persisted tile_world_size setting");
    RecordProjection {
        asset_id: record.action.primary().asset_id(),
        action_sha256: record.action.sha256(),
        object_sha256: primary.object_sha256.clone(),
        tile_world_size_bits: tile_world_size.to_bits(),
    }
}

fn decoded_primary_tile(project: &Path, asset_id: AssetId) -> acacia_terrain::TerrainTileData {
    let store = ProjectImportStore::open(project).expect("open terrain output store");
    let bytes = store
        .read_output(&ImportTarget::default(), asset_id)
        .expect("read terrain output")
        .expect("primary terrain output exists");
    acacia_terrain::tile_loader::decode_tile(&bytes).expect("decode public terrain tile")
}

fn independent_r32_normals(heightmap: &[u8], resolution: u32, tile_size: f32) -> Vec<u8> {
    assert_eq!(
        heightmap.len(),
        (resolution * resolution * 4) as usize,
        "reviewed terrain uses R32Float"
    );
    let height = |x: u32, y: u32| {
        let offset = ((y * resolution + x) * 4) as usize;
        f32::from_le_bytes(
            heightmap[offset..offset + 4]
                .try_into()
                .expect("one R32 height"),
        )
    };
    let spacing = tile_size / (resolution - 1) as f32;
    let mut normals = Vec::with_capacity((resolution * resolution * 4) as usize);
    for y in 0..resolution {
        for x in 0..resolution {
            let left = x.saturating_sub(1);
            let right = (x + 1).min(resolution - 1);
            let down = y.saturating_sub(1);
            let up = (y + 1).min(resolution - 1);
            let dx = (height(right, y) - height(left, y)) / ((right - left) as f32 * spacing);
            let dz = (height(x, up) - height(x, down)) / ((up - down) as f32 * spacing);
            let length = (dx * dx + 1.0 + dz * dz).sqrt();
            for component in [-dx / length, 1.0 / length, -dz / length] {
                normals.push(((component.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u8);
            }
            normals.push(u8::MAX);
        }
    }
    normals
}

#[derive(Debug, Eq, PartialEq)]
struct ArtifactProjection {
    type_name: String,
    object_sha256: Sha256Digest,
    dependencies: Vec<AssetId>,
}

fn artifact_projection(
    artifacts: &[ArtifactChange],
) -> BTreeMap<Option<String>, ArtifactProjection> {
    artifacts
        .iter()
        .map(|artifact| {
            (
                artifact.subasset.clone(),
                ArtifactProjection {
                    type_name: artifact.type_name.clone(),
                    object_sha256: artifact.object_sha256.clone(),
                    dependencies: artifact.dependencies.clone(),
                },
            )
        })
        .collect()
}

fn assert_artifact_digests_are_real(outcome: &ImportOutcome) {
    for artifact in &outcome.artifacts {
        assert_eq!(
            hash_file(&artifact.output_path).expect("rehash published terrain object"),
            artifact.object_sha256
        );
        assert!(
            fs::metadata(&artifact.output_path)
                .expect("inspect published terrain object")
                .is_file(),
            "published terrain object must be a regular file"
        );
    }
}

fn assert_single_tile_projection(outcome: &ImportOutcome) {
    assert_eq!(outcome.artifacts.len(), 1);
    let artifact = &outcome.artifacts[0];
    assert_eq!(artifact.asset_id, outcome.asset_id);
    assert_eq!(artifact.subasset, None);
    assert_eq!(artifact.type_name, "TerrainTileData");
    assert!(artifact.dependencies.is_empty());
}
