use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_animation3d::motion_matching::builder::build_database;
use acacia_animation3d::motion_matching::database::MotionDatabaseLoader;
use acacia_animation3d::{AnimationClip3D, LoadedClipSource, RetargetMap, Skeleton3D};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_import::ProjectImportService;
use acacia_loader::AssetServer;

use crate::montage_authoring::preview_server;
use crate::motion_database_authoring::{
    FeatureWeights, MotionDatabaseAuthoringError, MotionDatabaseBone, MotionDatabaseBuildConfig,
    MotionDatabaseBuildError, MotionDatabaseCheck, MotionDatabaseClip, MotionDatabaseDiagnostic,
    MotionDatabaseDocument, MotionDatabasePlayer, MotionDatabaseRetarget, MotionDatabaseSource, MotionDatabaseSubject,
};
use acacia_editor::state::EditorState;

use super::draft::{
    DraftSourceRevision, commit_draft_source_edit, load_imported, open_draft_source, prepare_animation_draft_creation,
    read_imported as read_imported_asset,
};
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, create_project_asset, open_project_dir_from_state,
};

const DEFAULT_SAMPLE_RATE: f32 = 30.0;
const DEFAULT_TRAJECTORY_TIMES: [f32; 3] = [0.2, 0.4, 0.6];

pub(crate) fn open_motion_database_source(
    state: &EditorState,
    asset_id: AssetId,
) -> Result<(PathBuf, MotionDatabaseDocument), MotionDatabaseAuthoringError> {
    open_draft_source(
        state,
        asset_id,
        "only authored .acaciadata motion databases are editable",
        MotionDatabaseAuthoringError::MotionDatabaseSource,
        MotionDatabaseDocument::parse,
    )
}

/// A new database searches one imported clip on its own skeleton, by trajectory
/// alone until pose bones are chosen for it. Creating it is one undo step;
/// returns the step and the database.
pub(crate) fn create_motion_database_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    clip: AssetId,
) -> Result<(AssetFilesystemOperation, AssetId), MotionDatabaseAuthoringError> {
    let (relative_path, imported): (String, AnimationClip3D) = prepare_animation_draft_creation(
        state,
        service.target(),
        name,
        clip,
        MotionDatabaseAuthoringError::Incompatible,
    )?;
    let document = MotionDatabaseDocument::new(MotionDatabaseSource::new(
        acacia_animation3d::engine::clip_skeleton_id(&imported),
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
    Ok(create_project_asset(
        service,
        state,
        &relative_path,
        document.source_bytes(),
    )?)
}

/// A clip plays through a map from the skeleton the map converts from.
pub(crate) fn read_motion_database_retarget(
    state: &EditorState,
    target: &ImportTarget,
    map: AssetId,
) -> Result<MotionDatabaseRetarget, MotionDatabaseAuthoringError> {
    let store = ProjectImportStore::open(Path::new(state.project_path())).map_err(EditorProjectError::from)?;
    let imported: RetargetMap = read_imported(state, &store, target, map)?;
    Ok(MotionDatabaseRetarget {
        map,
        source_skeleton: acacia_animation3d::engine::retarget_map_source_skeleton(&imported),
    })
}

/// Ask the imported assets what the importer would: every row that cannot bake
/// says so at once, and a draft with nothing to say bakes through the runtime's
/// own builder, so what previews is what applies. The import stays the final
/// authority, since applying runs it.
pub(crate) fn check_motion_database(
    state: &EditorState,
    target: &ImportTarget,
    document: &MotionDatabaseDocument,
) -> Result<MotionDatabaseCheck, MotionDatabaseAuthoringError> {
    use MotionDatabaseSubject::{Clip, Config, Skeleton as SkeletonRow};
    let source = document.source();
    let store = ProjectImportStore::open(Path::new(state.project_path())).map_err(EditorProjectError::from)?;
    let mut server = preview_server();
    server.register_loader(MotionDatabaseLoader);
    let mut check = MotionDatabaseCheck::default();
    let skeleton = match read_skeleton(state, &mut server, &store, target, source.skeleton) {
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
        match check_clip(state, &mut server, &store, target, source.skeleton, *entry) {
            Ok(loaded) => clips.push((entry.clip_source(), loaded)),
            Err(error) => check.diagnostics.push(diagnostic(Clip(index), error)),
        }
    }
    let Some(skeleton) = skeleton.filter(|_| check.diagnostics.is_empty()) else {
        return Ok(check);
    };
    match build_database(source.skeleton, &skeleton, &clips, &source.config) {
        Ok(database) => {
            check.player = Some(MotionDatabasePlayer::new(server, &database, source.skeleton, skeleton)?);
        }
        Err(error) => check.diagnostics.push(build_diagnostic(source, error)),
    }
    Ok(check)
}

fn read_skeleton(
    state: &EditorState,
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<Skeleton3D, MotionDatabaseAuthoringError> {
    let skeleton = read_imported(state, store, target, id)?;
    load_imported::<Skeleton3D, _>(
        state,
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
fn check_config(source: &MotionDatabaseSource, skeleton: &Skeleton3D, diagnostics: &mut Vec<MotionDatabaseDiagnostic>) {
    let before = diagnostics.len();
    for (index, bone) in source.config.pose_bones.iter().enumerate() {
        let named = acacia_animation3d::engine::skeleton_bone_names(skeleton)
            .iter()
            .filter(|name| *name == bone);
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
    state: &EditorState,
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    skeleton: AssetId,
    entry: MotionDatabaseClip,
) -> Result<LoadedClipSource<'static>, MotionDatabaseAuthoringError> {
    use MotionDatabaseAuthoringError::Incompatible;
    let clip: AnimationClip3D = read_imported(state, store, target, entry.clip_id)?;
    if acacia_animation3d::engine::clip_tracks(&clip).resident().is_err() {
        return Err(Incompatible(format!(
            "clip {} streams its curves in segments; disable streaming on clips baked into a motion database",
            entry.clip_id
        )));
    }
    load_imported::<AnimationClip3D, _>(state, server, store, target, entry.clip_id, Incompatible)?;
    let retarget = match entry.retarget {
        Some(retarget) => {
            let map: RetargetMap = read_imported(state, store, target, retarget.map)?;
            if acacia_animation3d::engine::retarget_map_source_skeleton(&map) != retarget.source_skeleton {
                return Err(Incompatible(format!(
                    "retarget map {} converts from skeleton {}, not the authored source skeleton {}",
                    retarget.map,
                    acacia_animation3d::engine::retarget_map_source_skeleton(&map),
                    retarget.source_skeleton
                )));
            }
            let from = read_skeleton(state, server, store, target, retarget.source_skeleton)?;
            read_skeleton(
                state,
                server,
                store,
                target,
                acacia_animation3d::engine::retarget_map_target_skeleton(&map),
            )?;
            load_imported::<RetargetMap, _>(state, server, store, target, retarget.map, Incompatible)?;
            Some((Arc::new(map), Arc::new(from)))
        }
        None => None,
    };
    LoadedClipSource::from_assets(Arc::new(clip), skeleton, retarget).map_err(|error| Incompatible(error.to_string()))
}

fn build_diagnostic(source: &MotionDatabaseSource, error: MotionDatabaseBuildError) -> MotionDatabaseDiagnostic {
    let row = match &error {
        MotionDatabaseBuildError::Clip { clip, .. } => source.clips.iter().position(|entry| entry.clip_id == *clip),
        _ => None,
    };
    let subject = row.map_or(MotionDatabaseSubject::Config, MotionDatabaseSubject::Clip);
    diagnostic(subject, error)
}

fn diagnostic(subject: MotionDatabaseSubject, message: impl std::fmt::Display) -> MotionDatabaseDiagnostic {
    MotionDatabaseDiagnostic {
        subject,
        message: message.to_string(),
    }
}

/// The bones in hierarchy order, each deep by how many parents it has.
fn bones(skeleton: &Skeleton3D) -> Vec<MotionDatabaseBone> {
    let bone_names = acacia_animation3d::engine::skeleton_bone_names(skeleton);
    let parent_indices = acacia_animation3d::engine::skeleton_parent_indices(skeleton);
    let mut depths: Vec<usize> = Vec::with_capacity(bone_names.len());
    let mut bones = Vec::with_capacity(bone_names.len());
    for (index, name) in bone_names.iter().enumerate() {
        let parent = parent_indices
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
    state: &EditorState,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<T, MotionDatabaseAuthoringError> {
    read_imported_asset(state, store, target, id, MotionDatabaseAuthoringError::Incompatible)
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
    open_project_dir_from_state(state)?;
    let check = check_motion_database(state, service.target(), candidate)?;
    if let Some(problem) = check.diagnostics.into_iter().next() {
        return Err(MotionDatabaseAuthoringError::Incompatible(problem.message));
    }
    commit_draft_source_edit(
        service,
        state,
        DraftSourceRevision {
            asset_id,
            expected_path,
            saved_bytes,
            candidate_bytes: candidate.source_bytes(),
        },
        "Edit motion database",
        MotionDatabaseAuthoringError::ExternalSourceChange,
        MotionDatabaseAuthoringError::MotionDatabaseSource,
    )
}
