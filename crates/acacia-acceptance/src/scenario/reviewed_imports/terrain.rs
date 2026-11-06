use std::{collections::BTreeMap, fs, path::Path, path::PathBuf};

use acacia_asset::{
    AssetKey, ImportTarget, ImporterSettingValue, ImporterSettings, ProjectImportStore,
    Sha256Digest, hash_file,
};
use acacia_core::AssetId;
use acacia_import::{ArtifactChange, ArtifactChangeKind, ImportOutcome, ProjectImportService};

use crate::{ObservationUnit, ObservationValue};

const TERRAIN_KEY: &str = "project://assets/reviewed-height.png";
const RESOLUTION: u32 = 5;
const SAME_ASSET_ID: &str = "equals the recorded pre-reimport source asset ID";
const ACTION_CHANGED: &str = "differs from the recorded tile_world_size=1 action digest";
const OBJECT_CHANGED: &str = "differs from the recorded tile_world_size=1 object digest";
const GENERATION_UNCHANGED: &str = "equals the recorded pre-reimport generation SHA";
const HEAD_UNCHANGED: &str = "byte-identical to the recorded pre-reimport HEAD bytes";
const ARTIFACTS_UNCHANGED: &str = "every artifact identity, dependency, and object digest equals \
the recorded pre-reimport projection";

#[derive(Debug)]
pub(super) struct TerrainBaseline {
    pub(super) source: PathBuf,
    asset_id: AssetId,
    record: RecordProjection,
    normal_map: Vec<u8>,
    artifacts: BTreeMap<Option<String>, ArtifactProjection>,
    generation: Sha256Digest,
    head_path: PathBuf,
    head_bytes: Vec<u8>,
}

#[derive(Debug)]
pub(super) struct ChangedTerrainObservation {
    source_asset_id: ObservationValue,
    tile_world_size: ObservationValue,
    action_digest: ObservationValue,
    object_digest: ObservationValue,
    stale_count: u64,
}

#[derive(Debug)]
pub(super) struct NoopTerrainObservation {
    result: ObservationValue,
    generation: ObservationValue,
    head: ObservationValue,
    changed_asset_count: u64,
    artifacts: ObservationValue,
    stale_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RecordProjection {
    asset_id: AssetId,
    action_sha256: Sha256Digest,
    object_sha256: Sha256Digest,
    tile_world_size_bits: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ArtifactProjection {
    asset_id: AssetId,
    type_name: String,
    object_sha256: Sha256Digest,
    dependencies: Vec<AssetId>,
}

pub(super) fn prepare_baseline(
    project: &Path,
    source: PathBuf,
    service: &ProjectImportService,
) -> Result<TerrainBaseline, String> {
    let initial = import_terrain(service, &source, terrain_settings(service, 1.0)?)?;
    validate_executed_single_tile(&initial)?;
    validate_artifact_digests(&initial)?;
    let record = record_projection(project)?;
    if record.asset_id != initial.asset_id {
        return Err(format!(
            "baseline manifest asset {} differs from import outcome {}",
            record.asset_id, initial.asset_id
        ));
    }
    if record.tile_world_size_bits != 1.0_f64.to_bits() {
        return Err(format!(
            "baseline tile_world_size observed {}",
            f64::from_bits(record.tile_world_size_bits)
        ));
    }
    let tile = decoded_primary_tile(project, initial.asset_id)?;
    let expected_normal = independent_r32_normals(&tile.heightmap, RESOLUTION, 1.0)?;
    if tile.normal_map != expected_normal {
        return Err(format!(
            "baseline normal map digest {} differs from independently derived digest {}",
            acacia_asset::hash_bytes(&tile.normal_map),
            acacia_asset::hash_bytes(&expected_normal)
        ));
    }
    let stale = service
        .stale_assets()
        .map_err(|error| format!("read baseline terrain stale set: {error}"))?;
    if !stale.is_empty() {
        return Err(format!(
            "baseline terrain remains stale after publication: {stale:?}"
        ));
    }
    let store = ProjectImportStore::open(project)
        .map_err(|error| format!("open baseline terrain store: {error}"))?;
    let generation = store
        .generation_sha256()
        .cloned()
        .ok_or_else(|| "baseline terrain import published no generation".to_owned())?;
    let head_path = store.head_path();
    let head_bytes = fs::read(&head_path)
        .map_err(|error| format!("read baseline project-import HEAD: {error}"))?;
    Ok(TerrainBaseline {
        source,
        asset_id: initial.asset_id,
        record,
        normal_map: tile.normal_map,
        artifacts: artifact_projection(&initial.artifacts),
        generation,
        head_path,
        head_bytes,
    })
}

pub(super) fn execute_changed(
    project: &Path,
    service: &ProjectImportService,
    baseline: &TerrainBaseline,
) -> Result<ChangedTerrainObservation, String> {
    let configured_id = service
        .configure_importer_settings(&baseline.source, terrain_settings(service, 8.0)?)
        .map_err(|error| format!("configure changed terrain setting: {error}"))?;
    let stale_before = service
        .stale_assets()
        .map_err(|error| format!("read changed-setting stale set: {error}"))?;
    let outcomes = service
        .import_all()
        .map_err(|error| format!("reimport terrain after settings change: {error}"))?;
    let [changed] = outcomes.as_slice() else {
        return Err(format!(
            "changed terrain reimport returned {} outcomes",
            outcomes.len()
        ));
    };
    validate_executed_single_tile(changed)?;
    validate_artifact_digests(changed)?;
    let record = record_projection(project)?;
    let tile = decoded_primary_tile(project, changed.asset_id)?;
    let expected_normal = independent_r32_normals(&tile.heightmap, RESOLUTION, 8.0)?;
    let semantic_eight = record.tile_world_size_bits == 8.0_f64.to_bits()
        && tile.normal_map == expected_normal
        && tile.normal_map != baseline.normal_map;
    let source_identity_matches = configured_id == baseline.asset_id
        && changed.asset_id == baseline.asset_id
        && record.asset_id == baseline.asset_id;
    let action_changed = record.action_sha256 != baseline.record.action_sha256
        && stale_before == [baseline.asset_id];
    let object_changed = record.object_sha256 != baseline.record.object_sha256;
    let stale_count = service
        .stale_assets()
        .map_err(|error| format!("read post-reimport stale set: {error}"))?
        .len() as u64;

    Ok(ChangedTerrainObservation {
        source_asset_id: ObservationValue::Text(if source_identity_matches {
            SAME_ASSET_ID.to_owned()
        } else {
            format!(
                "baseline={}; configured={configured_id}; outcome={}; manifest={}",
                baseline.asset_id, changed.asset_id, record.asset_id
            )
        }),
        tile_world_size: if semantic_eight {
            ObservationValue::U64(8)
        } else {
            ObservationValue::from_f64(f64::from_bits(record.tile_world_size_bits))
        },
        action_digest: ObservationValue::Text(if action_changed {
            ACTION_CHANGED.to_owned()
        } else {
            format!(
                "baseline={}; changed={}; pre-reimport-stale={stale_before:?}",
                baseline.record.action_sha256, record.action_sha256
            )
        }),
        object_digest: ObservationValue::Text(if object_changed {
            OBJECT_CHANGED.to_owned()
        } else {
            format!(
                "baseline={}; changed={}",
                baseline.record.object_sha256, record.object_sha256
            )
        }),
        stale_count,
    })
}

pub(super) fn execute_noop(
    project: &Path,
    service: &ProjectImportService,
    baseline: &TerrainBaseline,
) -> Result<NoopTerrainObservation, String> {
    let outcomes = service
        .import_all()
        .map_err(|error| format!("run unchanged terrain import: {error}"))?;
    let [outcome] = outcomes.as_slice() else {
        return Err(format!(
            "unchanged terrain reimport returned {} outcomes",
            outcomes.len()
        ));
    };
    validate_single_tile(outcome)?;
    validate_artifact_digests(outcome)?;
    let current_store = ProjectImportStore::open(project)
        .map_err(|error| format!("open no-op terrain store: {error}"))?;
    let generation_matches = current_store.generation_sha256() == Some(&baseline.generation);
    let current_head = fs::read(&baseline.head_path)
        .map_err(|error| format!("read no-op project-import HEAD: {error}"))?;
    let head_matches = current_head == baseline.head_bytes;
    let current_artifacts = artifact_projection(&outcome.artifacts);
    let artifacts_match = current_artifacts == baseline.artifacts
        && outcome
            .artifacts
            .iter()
            .all(|artifact| artifact.kind == ArtifactChangeKind::Unchanged);
    let changed_asset_count = outcome.changed_asset_ids().count() as u64;
    let stale_count = service
        .stale_assets()
        .map_err(|error| format!("read no-op stale set: {error}"))?
        .len() as u64;

    Ok(NoopTerrainObservation {
        result: ObservationValue::Text(if outcome.is_skipped() {
            "Skipped".to_owned()
        } else {
            "Executed".to_owned()
        }),
        generation: ObservationValue::Text(if generation_matches {
            GENERATION_UNCHANGED.to_owned()
        } else {
            format!(
                "baseline={}; current={:?}",
                baseline.generation,
                current_store.generation_sha256()
            )
        }),
        head: ObservationValue::Text(if head_matches {
            HEAD_UNCHANGED.to_owned()
        } else {
            format!(
                "baseline-bytes={}; baseline-digest={}; current-bytes={}; current-digest={}",
                baseline.head_bytes.len(),
                acacia_asset::hash_bytes(&baseline.head_bytes),
                current_head.len(),
                acacia_asset::hash_bytes(&current_head)
            )
        }),
        changed_asset_count,
        artifacts: ObservationValue::Text(if artifacts_match {
            ARTIFACTS_UNCHANGED.to_owned()
        } else {
            format!(
                "baseline={:?}; current={current_artifacts:?}; kinds={:?}",
                baseline.artifacts,
                outcome
                    .artifacts
                    .iter()
                    .map(|artifact| artifact.kind)
                    .collect::<Vec<_>>()
            )
        }),
        stale_count,
    })
}

impl ChangedTerrainObservation {
    pub(super) fn identity_observation(&self) -> (&'static str, ObservationValue) {
        ("source-asset.id", self.source_asset_id.clone())
    }

    pub(super) fn setting_observation(&self) -> (&'static str, ObservationUnit, ObservationValue) {
        (
            "terrain.tile-world-size",
            ObservationUnit::WorldUnits,
            self.tile_world_size.clone(),
        )
    }

    pub(super) fn digest_observations(&self) -> Vec<(&'static str, ObservationValue)> {
        vec![
            ("action.digest", self.action_digest.clone()),
            ("object.digest", self.object_digest.clone()),
        ]
    }

    pub(super) fn stale_observation(&self) -> (&'static str, ObservationUnit, ObservationValue) {
        (
            "stale-asset.count",
            ObservationUnit::Count,
            ObservationValue::U64(self.stale_count),
        )
    }
}

impl NoopTerrainObservation {
    pub(super) fn result_observation(&self) -> (&'static str, ObservationValue) {
        ("import.result", self.result.clone())
    }

    pub(super) fn generation_observations(&self) -> Vec<(&'static str, ObservationValue)> {
        vec![
            ("generation.sha", self.generation.clone()),
            ("project-import-head.bytes", self.head.clone()),
        ]
    }

    pub(super) fn changed_asset_observation(
        &self,
    ) -> (&'static str, ObservationUnit, ObservationValue) {
        (
            "changed-asset-id.count",
            ObservationUnit::Count,
            ObservationValue::U64(self.changed_asset_count),
        )
    }

    pub(super) fn artifact_observation(&self) -> (&'static str, ObservationValue) {
        ("artifact.projection", self.artifacts.clone())
    }

    pub(super) fn stale_observation(&self) -> (&'static str, ObservationUnit, ObservationValue) {
        (
            "stale-asset.count",
            ObservationUnit::Count,
            ObservationValue::U64(self.stale_count),
        )
    }
}

fn terrain_settings(
    service: &ProjectImportService,
    tile_world_size: f64,
) -> Result<ImporterSettings, String> {
    let defaults = service
        .catalog_snapshot()
        .map_err(|error| format!("read terrain worker catalog: {error}"))?
        .default_binding_for_source(Path::new("height.png"))
        .map_err(|error| format!("locate image importer in terrain worker catalog: {error}"))?
        .settings()
        .clone();
    let mut root = defaults.values().clone();
    root.insert(
        "asset_kind".to_owned(),
        ImporterSettingValue::String("terrain".to_owned()),
    );
    let terrain = root
        .get_mut("terrain")
        .and_then(ImporterSettingValue::as_table_mut)
        .ok_or_else(|| "terrain importer defaults have no terrain settings table".to_owned())?;
    terrain.insert(
        "resolution".to_owned(),
        ImporterSettingValue::Integer(i64::from(RESOLUTION)),
    );
    terrain.insert(
        "tile_world_size".to_owned(),
        ImporterSettingValue::Float(tile_world_size),
    );
    terrain.insert(
        "height_range".to_owned(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Float(-10.0),
            ImporterSettingValue::Float(90.0),
        ]),
    );
    terrain.insert(
        "format".to_owned(),
        ImporterSettingValue::String("r32_float".to_owned()),
    );
    terrain.insert(
        "r32_height_range".to_owned(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Float(-10.0),
            ImporterSettingValue::Float(90.0),
        ]),
    );
    terrain.insert(
        "tile_coordinates".to_owned(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Integer(2),
            ImporterSettingValue::Integer(3),
        ]),
    );
    terrain.insert(
        "splatmaps".to_owned(),
        ImporterSettingValue::Array(Vec::new()),
    );
    terrain.insert(
        "holes".to_owned(),
        ImporterSettingValue::String(String::new()),
    );
    terrain.insert(
        "detail_density".to_owned(),
        ImporterSettingValue::String(String::new()),
    );
    terrain.insert("split".to_owned(), ImporterSettingValue::Integer(1));
    ImporterSettings::new(root).map_err(|error| format!("build reviewed terrain settings: {error}"))
}

fn import_terrain(
    service: &ProjectImportService,
    source: &Path,
    settings: ImporterSettings,
) -> Result<ImportOutcome, String> {
    let mut transaction = service
        .begin()
        .map_err(|error| format!("begin reviewed terrain import: {error}"))?;
    transaction
        .configure_importer_settings(source, settings)
        .map_err(|error| format!("configure reviewed terrain import: {error}"))?;
    let outcome = transaction
        .import_file(source)
        .map_err(|error| format!("execute reviewed terrain import: {error}"))?;
    transaction
        .commit()
        .map_err(|error| format!("publish reviewed terrain import: {error}"))?;
    Ok(outcome)
}

fn record_projection(project: &Path) -> Result<RecordProjection, String> {
    let store = ProjectImportStore::open(project)
        .map_err(|error| format!("open terrain import store: {error}"))?;
    let manifest = store
        .manifest(&ImportTarget::default())
        .ok_or_else(|| "terrain target manifest is absent".to_owned())?;
    let key = AssetKey::parse(TERRAIN_KEY).map_err(|error| error.to_string())?;
    let record = manifest
        .get(&key)
        .ok_or_else(|| "reviewed terrain manifest record is absent".to_owned())?;
    let primary = record
        .outputs
        .iter()
        .find(|output| output.subasset.is_none())
        .ok_or_else(|| "reviewed terrain primary output is absent".to_owned())?;
    let tile_world_size = record
        .action
        .settings()
        .get("terrain")
        .and_then(ImporterSettingValue::as_table)
        .and_then(|terrain| terrain.get("tile_world_size"))
        .and_then(ImporterSettingValue::as_float)
        .ok_or_else(|| "persisted terrain tile_world_size is absent".to_owned())?;
    Ok(RecordProjection {
        asset_id: record.action.primary().asset_id(),
        action_sha256: record.action.sha256(),
        object_sha256: primary.object_sha256.clone(),
        tile_world_size_bits: tile_world_size.to_bits(),
    })
}

fn decoded_primary_tile(
    project: &Path,
    asset_id: AssetId,
) -> Result<acacia_terrain::TileData, String> {
    let store = ProjectImportStore::open(project)
        .map_err(|error| format!("open terrain output store: {error}"))?;
    let bytes = store
        .read_output(&ImportTarget::default(), asset_id)
        .map_err(|error| format!("read terrain output: {error}"))?
        .ok_or_else(|| "primary terrain output is absent".to_owned())?;
    acacia_terrain::tile_loader::decode_tile(&bytes)
        .map_err(|error| format!("decode public terrain tile: {error}"))
}

fn independent_r32_normals(
    heightmap: &[u8],
    resolution: u32,
    tile_size: f32,
) -> Result<Vec<u8>, String> {
    let expected_length = (resolution * resolution * 4) as usize;
    if heightmap.len() != expected_length {
        return Err(format!(
            "reviewed terrain heightmap has {} bytes, expected {expected_length}",
            heightmap.len()
        ));
    }
    let height = |x: u32, y: u32| -> Result<f32, String> {
        let offset = ((y * resolution + x) * 4) as usize;
        let bytes = heightmap
            .get(offset..offset + 4)
            .ok_or_else(|| format!("terrain height sample {x},{y} is absent"))?;
        Ok(f32::from_le_bytes(bytes.try_into().map_err(|_| {
            format!("terrain height sample {x},{y} is incomplete")
        })?))
    };
    let spacing = tile_size / (resolution - 1) as f32;
    let mut normals = Vec::with_capacity(expected_length);
    for y in 0..resolution {
        for x in 0..resolution {
            let left = x.saturating_sub(1);
            let right = (x + 1).min(resolution - 1);
            let down = y.saturating_sub(1);
            let up = (y + 1).min(resolution - 1);
            let dx = (height(right, y)? - height(left, y)?) / ((right - left) as f32 * spacing);
            let dz = (height(x, up)? - height(x, down)?) / ((up - down) as f32 * spacing);
            let length = (dx * dx + 1.0 + dz * dz).sqrt();
            for component in [-dx / length, 1.0 / length, -dz / length] {
                normals.push(((component.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u8);
            }
            normals.push(u8::MAX);
        }
    }
    Ok(normals)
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
                    asset_id: artifact.asset_id,
                    type_name: artifact.type_name.clone(),
                    object_sha256: artifact.object_sha256.clone(),
                    dependencies: artifact.dependencies.clone(),
                },
            )
        })
        .collect()
}

fn validate_artifact_digests(outcome: &ImportOutcome) -> Result<(), String> {
    for artifact in &outcome.artifacts {
        let actual = hash_file(&artifact.output_path).map_err(|error| {
            format!(
                "rehash published terrain object {}: {error}",
                artifact.output_path.display()
            )
        })?;
        if actual != artifact.object_sha256 {
            return Err(format!(
                "terrain artifact {} digest observed {actual}, expected {}",
                artifact.output_path.display(),
                artifact.object_sha256
            ));
        }
        let metadata = fs::metadata(&artifact.output_path).map_err(|error| {
            format!(
                "inspect published terrain object {}: {error}",
                artifact.output_path.display()
            )
        })?;
        if !metadata.is_file() {
            return Err(format!(
                "published terrain object {} is not a regular file",
                artifact.output_path.display()
            ));
        }
    }
    Ok(())
}

fn validate_executed_single_tile(outcome: &ImportOutcome) -> Result<(), String> {
    if !outcome.executed {
        return Err("terrain import unexpectedly returned Skipped".to_owned());
    }
    validate_single_tile(outcome)
}

fn validate_single_tile(outcome: &ImportOutcome) -> Result<(), String> {
    let [artifact] = outcome.artifacts.as_slice() else {
        return Err(format!(
            "terrain import returned {} artifacts",
            outcome.artifacts.len()
        ));
    };
    if artifact.asset_id != outcome.asset_id
        || artifact.subasset.is_some()
        || artifact.type_name != "acacia.terrain.tiledata"
        || !artifact.dependencies.is_empty()
    {
        return Err(format!(
            "terrain artifact projection observed id={}, source-id={}, subasset={:?}, type={}, \
             dependencies={:?}",
            artifact.asset_id,
            outcome.asset_id,
            artifact.subasset,
            artifact.type_name,
            artifact.dependencies
        ));
    }
    Ok(())
}
