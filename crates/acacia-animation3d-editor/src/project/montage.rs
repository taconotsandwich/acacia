use acacia_curve::Ease;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_animation3d::clip::ClipTrackStorage;
use acacia_animation3d::clip::streaming::ClipSegment;
use acacia_animation3d::clip_source::AnimationClipSource;
use acacia_animation3d::montage::{BlendParams, MontageDescriptor, MontageInterruption, MontageSectionDescriptor};
use acacia_animation3d::{AnimationClip3D, RetargetMap, Skeleton3D};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_import::ProjectImportService;
use acacia_loader::AssetServer;

use crate::montage_authoring::{MontageAuthoringError, MontageDocument, MontagePlayer, preview_server};
use acacia_editor::state::EditorState;

use super::draft::{
    DraftSourceRevision, commit_draft_source_edit, load_imported as load_imported_asset, open_draft_source,
    prepare_animation_draft_creation, read_imported as read_imported_asset,
};
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, create_project_asset, open_project_dir_from_state,
};

const DEFAULT_SLOT: &str = "default";
const FIRST_SECTION: &str = "Main";
const DEFAULT_BLEND: BlendParams = BlendParams {
    duration: 0.2,
    curve: Ease::Linear,
};

pub(crate) fn open_montage_source(
    state: &EditorState,
    asset_id: AssetId,
) -> Result<(PathBuf, MontageDocument), MontageAuthoringError> {
    open_draft_source(
        state,
        asset_id,
        "only authored .acaciadata montages are editable",
        MontageAuthoringError::MontageSource,
        MontageDocument::parse,
    )
}

/// A new montage plays all of one imported clip once. Creating it is one undo
/// step; returns the step and the montage.
pub(crate) fn create_montage_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    clip: AssetId,
) -> Result<(AssetFilesystemOperation, AssetId), MontageAuthoringError> {
    let (relative_path, imported): (String, AnimationClip3D) = prepare_animation_draft_creation(
        state,
        service.target(),
        name,
        clip,
        MontageAuthoringError::MontageSource,
    )?;
    let document = MontageDocument::new(MontageDescriptor {
        slot: DEFAULT_SLOT.into(),
        root_motion: false,
        blend_in: DEFAULT_BLEND,
        blend_out: DEFAULT_BLEND,
        blend_out_trigger: 0.0,
        interruption: MontageInterruption::default(),
        sections: vec![MontageSectionDescriptor {
            name: FIRST_SECTION.into(),
            clip: AnimationClipSource {
                clip_id: clip,
                retarget_map: None,
            },
            clip_start: 0.0,
            clip_end: imported.duration(),
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    })?;
    Ok(create_project_asset(
        service,
        state,
        &relative_path,
        document.source_bytes(),
    )?)
}

pub(crate) fn read_montage_player(
    state: &EditorState,
    target: &ImportTarget,
    document: &MontageDocument,
) -> Result<MontagePlayer, MontageAuthoringError> {
    document.descriptor().validate()?;
    let store = ProjectImportStore::open(Path::new(state.project_path())).map_err(EditorProjectError::from)?;
    let mut server = preview_server();
    let mut clips = HashMap::new();
    let mut skeleton_id = None;
    for section in &document.descriptor().sections {
        let source = section.clip;
        let bound_to = |error: MontageAuthoringError| {
            MontageAuthoringError::MontageSource(format!("section {:?}: {error}", section.name))
        };
        let clip: AnimationClip3D = read_imported(state, &store, target, source.clip_id).map_err(bound_to)?;
        if let ClipTrackStorage::Segmented(index) = acacia_animation3d::engine::clip_tracks(&clip) {
            for segment in index.segments() {
                load::<ClipSegment>(state, &mut server, &store, target, segment.id).map_err(bound_to)?;
            }
        }
        load::<AnimationClip3D>(state, &mut server, &store, target, source.clip_id).map_err(bound_to)?;
        let target_skeleton = match source.retarget_map {
            Some(map_id) => {
                let map: RetargetMap = read_imported(state, &store, target, map_id).map_err(bound_to)?;
                let source_skeleton = acacia_animation3d::engine::retarget_map_source_skeleton(&map);
                let target_skeleton = acacia_animation3d::engine::retarget_map_target_skeleton(&map);
                for skeleton in [source_skeleton, target_skeleton] {
                    load::<Skeleton3D>(state, &mut server, &store, target, skeleton).map_err(bound_to)?;
                }
                load::<RetargetMap>(state, &mut server, &store, target, map_id).map_err(bound_to)?;
                target_skeleton
            }
            None => acacia_animation3d::engine::clip_skeleton_id(&clip),
        };
        if *skeleton_id.get_or_insert(target_skeleton) != target_skeleton {
            return Err(MontageAuthoringError::MontageSource(format!(
                "section {:?} plays on a different skeleton than the sections before it",
                section.name
            )));
        }
        clips.insert(source.clip_id, clip.duration());
    }
    let montage = document.compile(|source| clips.get(&source.clip_id).copied())?;
    let skeleton_id = skeleton_id.expect("a validated montage has a section");
    let skeleton: Skeleton3D = read_imported(state, &store, target, skeleton_id)?;
    MontagePlayer::new(server, montage, skeleton_id, skeleton)
}

fn read_imported<T: Asset + serde::de::DeserializeOwned>(
    state: &EditorState,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<T, MontageAuthoringError> {
    read_imported_asset(state, store, target, id, MontageAuthoringError::MontageSource)
}

fn load<T: Asset>(
    state: &EditorState,
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<(), MontageAuthoringError> {
    load_imported_asset::<T, _>(state, server, store, target, id, MontageAuthoringError::MontageSource)
}

/// Compile a draft against the imported clips and load what it plays, so what
/// previews is what applies. All of it comes from one committed generation.
pub(crate) fn commit_montage_edit(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: AssetId,
    expected_path: &Path,
    saved_bytes: &[u8],
    candidate: &MontageDocument,
) -> Result<AssetFilesystemOperation, MontageAuthoringError> {
    open_project_dir_from_state(state)?;
    read_montage_player(state, service.target(), candidate)?;
    commit_draft_source_edit(
        service,
        state,
        DraftSourceRevision {
            asset_id,
            expected_path,
            saved_bytes,
            candidate_bytes: candidate.source_bytes(),
        },
        "Edit montage",
        MontageAuthoringError::ExternalSourceChange,
        MontageAuthoringError::MontageSource,
    )
}
