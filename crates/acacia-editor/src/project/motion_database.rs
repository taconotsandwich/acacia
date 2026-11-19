use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_animation3d::motion_matching::builder::build_database;
use acacia_animation3d::motion_matching::database::MotionDatabaseLoader;
use acacia_animation3d::{AnimationClip3D, LoadedClipSource, RetargetMap, Skeleton};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_import::ProjectImportService;
use acacia_loader::AssetServer;

use crate::montage_authoring::preview_server;
use crate::motion_database_authoring::{
    FeatureWeights, MotionDatabaseAuthoringError, MotionDatabaseBone, MotionDatabaseBuildConfig,
    MotionDatabaseBuildError, MotionDatabaseCheck, MotionDatabaseClip, MotionDatabaseDiagnostic,
    MotionDatabaseDocument, MotionDatabasePlayer, MotionDatabaseRetarget, MotionDatabaseSource,
    MotionDatabaseSubject,
};
use crate::state::EditorState;

use super::asset_document::AssetDocument;
use super::paths::{normalize_asset_stem, open_project_dir_from_state, resolve_asset_source_file};
use super::retarget::{load_imported, read_imported_bytes};
use super::{AssetFilesystemOperation, EditorProjectError, import_project_asset};

const DEFAULT_SAMPLE_RATE: f32 = 30.0;
const DEFAULT_TRAJECTORY_TIMES: [f32; 3] = [0.2, 0.4, 0.6];

pub(crate) fn open_motion_database_source(
    state: &EditorState,
    asset_id: AssetId,
) -> Result<(PathBuf, MotionDatabaseDocument), MotionDatabaseAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let entry = store
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let path = editable_source_path(&project_dir, entry.path())?;
    let document = MotionDatabaseDocument::parse(&std::fs::read(&path)?)?;
    Ok((path, document))
}

fn editable_source_path(
    project: &Path,
    source: &str,
) -> Result<PathBuf, MotionDatabaseAuthoringError> {
    if source.contains('#')
        || Path::new(source).extension().and_then(|ext| ext.to_str()) != Some("acaciadata")
    {
        return Err(MotionDatabaseAuthoringError::Source(
            "only authored .acaciadata motion databases are editable".into(),
        ));
    }
    resolve_asset_source_file(project, source)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source.into()).into())
}

/// A new database searches one imported clip on its own skeleton, by trajectory
/// alone until pose bones are chosen for it.
pub(crate) fn create_motion_database_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    clip: AssetId,
) -> Result<AssetId, MotionDatabaseAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/animations/{stem}.acaciadata");
    let path = project_dir.join(&relative_path);
    if path.exists() {
        let path = path.display().to_string();
        return Err(EditorProjectError::AssetPathExists(path).into());
    }
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let imported: AnimationClip3D = read_imported(&store, service.target(), clip)?;
    let document = MotionDatabaseDocument::new(MotionDatabaseSource::new(
        imported.skeleton_id,
        MotionDatabaseBuildConfig {
            sample_rate: DEFAULT_SAMPLE_RATE,
            pose_bones: Vec::new(),
            trajectory_times: DEFAULT_TRAJECTORY_TIMES.to_vec(),
            weights: FeatureWeights::default(),
        },
        vec![MotionDatabaseClip {
            clip_id: clip,
            retarget: None,
        }],
    ))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, document.source_bytes())?;
    import_project_asset(service, state, &relative_path, false).map_err(|error| {
        let _ = std::fs::remove_file(&path);
        error.into()
    })
}

/// A clip plays through a map from the skeleton the map converts from.
pub(crate) fn read_motion_database_retarget(
    project: &Path,
    target: &ImportTarget,
    map: AssetId,
) -> Result<MotionDatabaseRetarget, MotionDatabaseAuthoringError> {
    let store = ProjectImportStore::open(project).map_err(EditorProjectError::from)?;
    let imported: RetargetMap = read_imported(&store, target, map)?;
    Ok(MotionDatabaseRetarget {
        map,
        source_skeleton: imported.source_skeleton(),
    })
}

/// Ask the imported assets what the importer would: every row that cannot bake
/// says so at once, and a draft with nothing to say bakes through the runtime's
/// own builder, so what previews is what applies. The import stays the final
/// authority, since applying runs it.
pub(crate) fn check_motion_database(
    project: &Path,
    target: &ImportTarget,
    document: &MotionDatabaseDocument,
) -> Result<MotionDatabaseCheck, MotionDatabaseAuthoringError> {
    use MotionDatabaseSubject::{Clip, Config, Skeleton as SkeletonRow};
    let source = document.source();
    let store = ProjectImportStore::open(project).map_err(EditorProjectError::from)?;
    let mut server = preview_server();
    server.register_loader(MotionDatabaseLoader);
    let mut check = MotionDatabaseCheck::default();
    let skeleton = match read_skeleton(&mut server, &store, target, source.skeleton) {
        Ok(skeleton) => {
            check.bones = bones(&skeleton);
            check_config(source, &skeleton, &mut check.diagnostics);
            Some(skeleton)
        }
        Err(error) => {
            check.diagnostics.push(diagnostic(SkeletonRow, error));
            None
        }
    };
    if source.clips.is_empty() {
        check
            .diagnostics
            .push(diagnostic(Config, "Add a clip to bake the database."));
    }
    let mut clips = Vec::with_capacity(source.clips.len());
    for (index, entry) in source.clips.iter().enumerate() {
        match check_clip(&mut server, &store, target, source.skeleton, *entry) {
            Ok(loaded) => clips.push((entry.clip_source(), loaded)),
            Err(error) => check.diagnostics.push(diagnostic(Clip(index), error)),
        }
    }
    let Some(skeleton) = skeleton.filter(|_| check.diagnostics.is_empty()) else {
        return Ok(check);
    };
    match build_database(source.skeleton, &skeleton, &clips, &source.config) {
        Ok(database) => {
            check.player = Some(MotionDatabasePlayer::new(
                server,
                &database,
                source.skeleton,
                skeleton,
            )?);
        }
        Err(error) => check.diagnostics.push(build_diagnostic(source, error)),
    }
    Ok(check)
}

fn read_skeleton(
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<Skeleton, MotionDatabaseAuthoringError> {
    let skeleton = read_imported(store, target, id)?;
    load_imported::<Skeleton, _>(
        server,
        store,
        target,
        id,
        MotionDatabaseAuthoringError::Incompatible,
    )?;
    Ok(skeleton)
}

/// Each pose bone says for itself whether the skeleton has it. The rest is the
/// builder's to judge, which it can do with no clips.
fn check_config(
    source: &MotionDatabaseSource,
    skeleton: &Skeleton,
    diagnostics: &mut Vec<MotionDatabaseDiagnostic>,
) {
    let before = diagnostics.len();
    for (index, bone) in source.config.pose_bones.iter().enumerate() {
        let named = skeleton.bone_names.iter().filter(|name| *name == bone);
        let problem = match named.count() {
            0 => MotionDatabaseBuildError::MissingBone(bone.clone()),
            1 => continue,
            _ => MotionDatabaseBuildError::AmbiguousBone(bone.clone()),
        };
        diagnostics.push(diagnostic(MotionDatabaseSubject::PoseBone(index), problem));
    }
    if diagnostics.len() == before
        && let Err(error) = build_database(source.skeleton, skeleton, &[], &source.config)
    {
        diagnostics.push(diagnostic(MotionDatabaseSubject::Config, error));
    }
}

/// What the importer asks of a clip before baking it. The server keeps what the
/// clip reads, for the preview to play the bake with.
fn check_clip(
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    skeleton: AssetId,
    entry: MotionDatabaseClip,
) -> Result<LoadedClipSource<'static>, MotionDatabaseAuthoringError> {
    use MotionDatabaseAuthoringError::Incompatible;
    let clip: AnimationClip3D = read_imported(store, target, entry.clip_id)?;
    if clip.tracks.resident().is_err() {
        return Err(Incompatible(format!(
            "clip {} streams its curves in segments; disable streaming on clips baked into a motion database",
            entry.clip_id
        )));
    }
    load_imported::<AnimationClip3D, _>(server, store, target, entry.clip_id, Incompatible)?;
    let retarget = match entry.retarget {
        Some(retarget) => {
            let map: RetargetMap = read_imported(store, target, retarget.map)?;
            if map.source_skeleton() != retarget.source_skeleton {
                return Err(Incompatible(format!(
                    "retarget map {} converts from skeleton {}, not the authored source skeleton {}",
                    retarget.map,
                    map.source_skeleton(),
                    retarget.source_skeleton
                )));
            }
            let from = read_skeleton(server, store, target, retarget.source_skeleton)?;
            read_skeleton(server, store, target, map.target_skeleton())?;
            load_imported::<RetargetMap, _>(server, store, target, retarget.map, Incompatible)?;
            Some((Arc::new(map), Arc::new(from)))
        }
        None => None,
    };
    LoadedClipSource::from_assets(Arc::new(clip), skeleton, retarget)
        .map_err(|error| Incompatible(error.to_string()))
}

fn build_diagnostic(
    source: &MotionDatabaseSource,
    error: MotionDatabaseBuildError,
) -> MotionDatabaseDiagnostic {
    let row = match &error {
        MotionDatabaseBuildError::Clip { clip, .. } => {
            source.clips.iter().position(|entry| entry.clip_id == *clip)
        }
        _ => None,
    };
    let subject = row.map_or(MotionDatabaseSubject::Config, MotionDatabaseSubject::Clip);
    diagnostic(subject, error)
}

fn diagnostic(
    subject: MotionDatabaseSubject,
    message: impl std::fmt::Display,
) -> MotionDatabaseDiagnostic {
    MotionDatabaseDiagnostic {
        subject,
        message: message.to_string(),
    }
}

/// The bones in hierarchy order, each deep by how many parents it has.
fn bones(skeleton: &Skeleton) -> Vec<MotionDatabaseBone> {
    let mut depths: Vec<usize> = Vec::with_capacity(skeleton.bone_names.len());
    let mut bones = Vec::with_capacity(skeleton.bone_names.len());
    for (index, name) in skeleton.bone_names.iter().enumerate() {
        let parent = skeleton
            .parent_indices
            .get(index)
            .and_then(|parent| usize::try_from(*parent).ok());
        let depth = parent
            .and_then(|parent| depths.get(parent))
            .map_or(0, |depth| depth + 1);
        depths.push(depth);
        bones.push(MotionDatabaseBone {
            name: name.clone(),
            depth,
        });
    }
    bones
}

fn read_imported<T: Asset + serde::de::DeserializeOwned>(
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<T, MotionDatabaseAuthoringError> {
    use MotionDatabaseAuthoringError::Incompatible;
    let bytes = read_imported_bytes::<T, _>(store, target, id, Incompatible)?;
    acacia_animation3d::asset_codec::decode(&bytes)
        .map_err(|error| Incompatible(format!("cannot decode asset {id}: {error}")))
}

/// Journaled like any asset edit, and refused if the source moved on from the
/// revision the draft was made against, or if the draft cannot bake.
pub(crate) fn commit_motion_database_edit(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: AssetId,
    expected_path: &Path,
    saved_bytes: &[u8],
    candidate: &MotionDatabaseDocument,
) -> Result<AssetFilesystemOperation, MotionDatabaseAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let check = check_motion_database(&project_dir, service.target(), candidate)?;
    if let Some(problem) = check.diagnostics.into_iter().next() {
        return Err(MotionDatabaseAuthoringError::Incompatible(problem.message));
    }
    let text = std::str::from_utf8(candidate.source_bytes())
        .map_err(|error| MotionDatabaseAuthoringError::Source(error.to_string()))?
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| MotionDatabaseAuthoringError::Source(error.to_string()))?;
    let document = AssetDocument::open(state, &asset_id.to_string())?;
    if document.source_file != expected_path {
        return Err(MotionDatabaseAuthoringError::ExternalSourceChange);
    }
    let stem = expected_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| asset_id.to_string());
    let saved = acacia_asset::hash_bytes(saved_bytes);
    let operation = document.edit(
        service,
        state,
        format!("Edit motion database {stem}"),
        Some(&saved),
        |source| {
            *source = text;
            Ok(())
        },
    )?;
    Ok(operation)
}
