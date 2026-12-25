use std::path::{Path, PathBuf};

use acacia_animation3d::clip::streaming::ClipSegment;
use acacia_animation3d::{AnimationClip3D, ClipTrackStorage, Skeleton3D};
use acacia_asset::{ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::{Asset, AssetId};
use acacia_import::{ImportOptions, ProjectImportService};

use crate::retarget_authoring::{RetargetAuthoringError, RetargetMapDocument, RetargetMotionPreview};
use acacia_editor::state::EditorState;

use super::draft::{
    editable_source_path as draft_editable_source_path, open_draft_source, read_imported as read_imported_asset,
    read_imported_bytes, report_undecodable,
};
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, SourceRewrite, open_project_dir_from_state,
    write_project_file_atomically,
};

#[path = "retarget/create.rs"]
mod create;
pub(crate) use create::create_retarget_map;

pub(crate) fn open_retarget_map_source(
    state: &EditorState,
    asset_id: AssetId,
) -> Result<(PathBuf, RetargetMapDocument), RetargetAuthoringError> {
    open_draft_source(
        state,
        asset_id,
        "only authored .acaciadata retarget maps are editable",
        RetargetAuthoringError::RetargetSource,
        RetargetMapDocument::parse,
    )
}

fn editable_source_path(project: &Path, source: &str) -> Result<PathBuf, RetargetAuthoringError> {
    // A generated fragment is not independently authored; never rewrite its containing model.
    draft_editable_source_path(
        project,
        source,
        "only authored .acaciadata retarget maps are editable",
        RetargetAuthoringError::RetargetSource,
    )
}

pub(crate) fn read_retarget_skeletons(
    state: &EditorState,
    target: &ImportTarget,
    document: &RetargetMapDocument,
) -> Result<(Skeleton3D, Skeleton3D), RetargetAuthoringError> {
    let store = ProjectImportStore::open(Path::new(state.project_path())).map_err(EditorProjectError::from)?;
    read_skeleton_pair(state, &store, target, document)
}

fn read_skeleton_pair(
    state: &EditorState,
    store: &ProjectImportStore,
    target: &ImportTarget,
    document: &RetargetMapDocument,
) -> Result<(Skeleton3D, Skeleton3D), RetargetAuthoringError> {
    Ok((
        read_imported(state, store, target, document.descriptor().source_skeleton)?,
        read_imported(state, store, target, document.descriptor().target_skeleton)?,
    ))
}

pub(crate) fn read_retarget_preview(
    state: &EditorState,
    target: &ImportTarget,
    document: &RetargetMapDocument,
    clip_id: AssetId,
) -> Result<RetargetMotionPreview, RetargetAuthoringError> {
    // All dependencies come from one committed generation and the active target.
    let store = ProjectImportStore::open(Path::new(state.project_path())).map_err(EditorProjectError::from)?;
    let (source, destination) = read_skeleton_pair(state, &store, target, document)?;
    let clip: AnimationClip3D = read_imported(state, &store, target, clip_id)?;
    let mut segments = Vec::new();
    if let ClipTrackStorage::Segmented(index) = acacia_animation3d::engine::clip_tracks(&clip) {
        for reference in index.segments() {
            let bytes = read_imported_bytes::<ClipSegment, _>(
                &store,
                target,
                reference.id,
                RetargetAuthoringError::RetargetSource,
            )?;
            segments.push((reference.id, bytes));
        }
    }
    RetargetMotionPreview::new(document, source, destination, clip)?.with_segments(segments, |id, message| {
        report_undecodable(state, &store, target, id, message);
    })
}

/// The bytes of an imported asset, checked to be of the type it is asked for.
fn read_imported<T: Asset + serde::de::DeserializeOwned>(
    state: &EditorState,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<T, RetargetAuthoringError> {
    read_imported_asset(state, store, target, id, RetargetAuthoringError::RetargetSource)
}

pub(crate) fn commit_retarget_map_edit(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: AssetId,
    expected_path: &Path,
    saved_bytes: &[u8],
    candidate: &RetargetMapDocument,
) -> Result<AssetFilesystemOperation, RetargetAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (source, target) = read_retarget_skeletons(state, service.target(), candidate)?;
    candidate.validate(&source, &target)?;
    let mut transaction = service.begin().map_err(EditorProjectError::from)?;
    let before_generation_sha256 = transaction.base_generation_sha256().cloned().ok_or_else(|| {
        RetargetAuthoringError::RetargetSource("retarget map needs a committed import generation".into())
    })?;
    let entry = transaction
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_file = editable_source_path(&project_dir, entry.path())?;
    if source_file != expected_path {
        return Err(RetargetAuthoringError::ExternalSourceChange);
    }
    let before_bytes = std::fs::read(&source_file)?;
    RetargetMapDocument::check_saved_source(saved_bytes, &before_bytes)?;
    let label = format!(
        "Edit retarget map {}",
        source_file.file_stem().unwrap_or_default().to_string_lossy()
    );
    let after_bytes = candidate.source_bytes().to_vec();
    if before_bytes == after_bytes {
        return Ok(AssetFilesystemOperation::unchanged(
            label,
            project_dir,
            before_generation_sha256,
        ));
    }
    write_project_file_atomically(&source_file, &after_bytes)?;
    if let Err(error) = transaction.import_file_with_options(&source_file, ImportOptions { force: true }) {
        // The import transaction still owns the write fence; dropping it aborts publication.
        restore_source(&source_file, Some(&before_bytes), &after_bytes)?;
        return Err(EditorProjectError::from(error).into());
    }
    finish_map_write(
        service,
        state,
        transaction,
        PendingMapWrite {
            project_dir,
            source_file,
            asset_id,
            label,
            before_generation_sha256,
            before_bytes: Some(before_bytes),
            after_bytes,
        },
    )
}

struct PendingMapWrite {
    project_dir: PathBuf,
    source_file: PathBuf,
    asset_id: AssetId,
    label: String,
    before_generation_sha256: Sha256Digest,
    before_bytes: Option<Vec<u8>>,
    after_bytes: Vec<u8>,
}

fn finish_map_write(
    service: &ProjectImportService,
    state: &mut EditorState,
    transaction: acacia_import::ProjectImportTransaction<'_>,
    pending: PendingMapWrite,
) -> Result<AssetFilesystemOperation, RetargetAuthoringError> {
    let PendingMapWrite {
        project_dir,
        source_file,
        asset_id,
        label,
        before_generation_sha256,
        before_bytes,
        after_bytes,
    } = pending;
    let after_generation_sha256 = match transaction.commit() {
        Ok(generation) => generation,
        Err(error) => {
            rollback_edit(
                service,
                &source_file,
                before_bytes.as_deref(),
                &after_bytes,
                &before_generation_sha256,
                &before_generation_sha256,
            )?;
            return Err(EditorProjectError::from(error).into());
        }
    };
    let rewrite = SourceRewrite {
        label,
        project_dir,
        before_generation: before_generation_sha256,
        after_generation: after_generation_sha256,
        file: source_file,
        asset_id,
        before_bytes,
        after_bytes,
    };
    match rewrite.journal(service, state) {
        Ok(operation) => Ok(operation),
        Err(error) => {
            rollback_edit(
                service,
                &rewrite.file,
                rewrite.before_bytes.as_deref(),
                &rewrite.after_bytes,
                &rewrite.after_generation,
                &rewrite.before_generation,
            )?;
            Err(error.into())
        }
    }
}

fn rollback_edit(
    service: &ProjectImportService,
    file: &Path,
    saved_bytes: Option<&[u8]>,
    candidate_bytes: &[u8],
    expected_after: &Sha256Digest,
    before: &Sha256Digest,
) -> Result<(), RetargetAuthoringError> {
    let activation = service
        .prepare_generation_activation(expected_after, before)
        .map_err(EditorProjectError::from)?;
    restore_source(file, saved_bytes, candidate_bytes)?;
    activation.commit().map_err(EditorProjectError::from)?;
    Ok(())
}

fn restore_source(
    file: &Path,
    saved_bytes: Option<&[u8]>,
    candidate_bytes: &[u8],
) -> Result<(), RetargetAuthoringError> {
    RetargetMapDocument::check_saved_source(candidate_bytes, &std::fs::read(file)?)?;
    if let Some(bytes) = saved_bytes {
        write_project_file_atomically(file, bytes)?;
    } else {
        std::fs::remove_file(file)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/project/retarget.rs"]
mod tests;
