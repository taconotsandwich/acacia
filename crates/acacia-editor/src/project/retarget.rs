use std::path::{Path, PathBuf};

use acacia_animation3d::clip::streaming::ClipSegment;
use acacia_animation3d::{AnimationClip3D, ClipTrackStorage, Skeleton};
use acacia_asset::{ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::{Asset, AssetId};
use acacia_import::{ImportOptions, ProjectImportService};
use acacia_loader::{AssetServer, DevelopmentCatalog};

use crate::EditorTransactionId;
use crate::retarget_authoring::{
    RetargetAuthoringError, RetargetMapDocument, RetargetMotionPreview,
};
use crate::state::EditorState;

use super::paths::{
    open_project_dir_from_state, resolve_asset_source_file, write_project_file_atomically,
};
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    asset_entries_from_store,
};

#[path = "retarget/create.rs"]
mod create;
pub(crate) use create::create_retarget_map;

pub(crate) fn open_retarget_map_source(
    state: &EditorState,
    asset_id: AssetId,
) -> Result<(PathBuf, RetargetMapDocument), RetargetAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let entry = store
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let path = editable_source_path(&project_dir, entry.path())?;
    let document = RetargetMapDocument::parse(&std::fs::read(&path)?)?;
    Ok((path, document))
}

fn editable_source_path(project: &Path, source: &str) -> Result<PathBuf, RetargetAuthoringError> {
    // A generated fragment is not independently authored; never rewrite its containing model.
    if source.contains('#')
        || Path::new(source).extension().and_then(|ext| ext.to_str()) != Some("acaciadata")
    {
        return Err(RetargetAuthoringError::Source(
            "only authored .acaciadata retarget maps are editable".into(),
        ));
    }
    resolve_asset_source_file(project, source)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source.into()).into())
}

pub(crate) fn read_retarget_skeletons(
    project: &Path,
    target: &ImportTarget,
    document: &RetargetMapDocument,
) -> Result<(Skeleton, Skeleton), RetargetAuthoringError> {
    let store = ProjectImportStore::open(project).map_err(EditorProjectError::from)?;
    read_skeleton_pair(&store, target, document)
}

fn read_skeleton_pair(
    store: &ProjectImportStore,
    target: &ImportTarget,
    document: &RetargetMapDocument,
) -> Result<(Skeleton, Skeleton), RetargetAuthoringError> {
    Ok((
        read_imported(store, target, document.descriptor().source_skeleton)?,
        read_imported(store, target, document.descriptor().target_skeleton)?,
    ))
}

pub(crate) fn read_retarget_preview(
    project: &Path,
    target: &ImportTarget,
    document: &RetargetMapDocument,
    clip_id: AssetId,
) -> Result<RetargetMotionPreview, RetargetAuthoringError> {
    // All dependencies come from one committed generation and the active target.
    let store = ProjectImportStore::open(project).map_err(EditorProjectError::from)?;
    let (source, destination) = read_skeleton_pair(&store, target, document)?;
    let clip: AnimationClip3D = read_imported(&store, target, clip_id)?;
    let mut segments = Vec::new();
    if let ClipTrackStorage::Segmented(index) = &clip.tracks {
        for reference in index.segments() {
            let bytes = read_imported_bytes::<ClipSegment, _>(
                &store,
                target,
                reference.id,
                RetargetAuthoringError::Source,
            )?;
            segments.push((reference.id, bytes));
        }
    }
    RetargetMotionPreview::new(document, source, destination, clip)?.with_segments(segments)
}

/// The bytes of an imported asset, checked to be of the type it is asked for.
pub(super) fn read_imported_bytes<T: Asset, E: From<EditorProjectError>>(
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
    unreadable: fn(String) -> E,
) -> Result<Vec<u8>, E> {
    let output = store
        .manifest(target)
        .and_then(|manifest| manifest.output(id))
        .ok_or_else(|| {
            unreadable(format!(
                "asset {id} has no imported output for {}",
                target.cache_key()
            ))
        })?;
    if output.type_name != T::TYPE_NAME {
        return Err(unreadable(format!(
            "asset {id} is {}, expected {}",
            output.type_name,
            T::TYPE_NAME
        )));
    }
    store
        .read_output(target, id)
        .map_err(EditorProjectError::from)?
        .ok_or_else(|| unreadable(format!("asset {id} is unavailable")))
}

/// Puts an imported asset on a preview's server. The server finds what an asset
/// depends on through its catalogs, so each asset gets an entry here even though
/// its bytes come straight from the store.
pub(super) fn load_imported<T: Asset, E: From<EditorProjectError>>(
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
    unreadable: fn(String) -> E,
) -> Result<(), E> {
    if server.get_handle::<T>(id).is_none() {
        let bytes = read_imported_bytes::<T, E>(store, target, id, unreadable)?;
        let mut catalog = DevelopmentCatalog::new();
        catalog.register(id, T::TYPE_NAME, "project-import", None);
        server.add_catalog(catalog);
        server.load_from_bytes::<T>(id, &bytes);
        server.process_dependencies();
    }
    Ok(())
}

fn read_imported<T: Asset + serde::de::DeserializeOwned>(
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<T, RetargetAuthoringError> {
    let bytes = read_imported_bytes::<T, _>(store, target, id, RetargetAuthoringError::Source)?;
    acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
        RetargetAuthoringError::Source(format!("cannot decode asset {id}: {error}"))
    })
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
    let (source, target) = read_retarget_skeletons(&project_dir, service.target(), candidate)?;
    candidate.validate(&source, &target)?;
    let mut transaction = service.begin().map_err(EditorProjectError::from)?;
    let before_generation_sha256 =
        transaction
            .base_generation_sha256()
            .cloned()
            .ok_or_else(|| {
                RetargetAuthoringError::Source(
                    "retarget map needs a committed import generation".into(),
                )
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
        source_file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
    );
    let after_bytes = candidate.source_bytes().to_vec();
    if before_bytes == after_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: EditorTransactionId::new(),
            label,
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: vec![],
            rewrites: vec![],
        });
    }
    write_project_file_atomically(&source_file, &after_bytes)?;
    if let Err(error) =
        transaction.import_file_with_options(&source_file, ImportOptions { force: true })
    {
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
    let outcome = (|| -> Result<_, EditorProjectError> {
        let store = ProjectImportStore::open_generation(&project_dir, &after_generation_sha256)?;
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)
    })();
    let assets = match outcome {
        Ok(result) => result,
        Err(error) => {
            rollback_edit(
                service,
                &source_file,
                before_bytes.as_deref(),
                &after_bytes,
                &after_generation_sha256,
                &before_generation_sha256,
            )?;
            return Err(error.into());
        }
    };
    let transaction_id = state.record_asset_filesystem_edit(label.clone(), assets);
    state.clear_asset_import_diagnostics([asset_id.to_string().as_str()]);
    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: vec![],
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id,
            before_bytes,
            after_bytes,
        }],
    })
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
