use super::*;
use crate::retarget_authoring::{RetargetMapDescriptor, UnmappedBonePolicy};
use acacia_editor::project::{normalize_asset_stem, writable_project_relative_file};
use std::io::Write;

pub(crate) fn create_retarget_map(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    source: AssetId,
    target: AssetId,
) -> Result<(AssetFilesystemOperation, AssetId), RetargetAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative = format!("assets/animations/{stem}.acaciadata");
    let (_, source_file) = writable_project_relative_file(&project_dir, &relative)?;
    let candidate = RetargetMapDocument::new(RetargetMapDescriptor {
        source_skeleton: source,
        target_skeleton: target,
        mappings: Vec::new(),
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    })?;
    let (source, target) = read_retarget_skeletons(&project_dir, service.target(), &candidate)?;
    candidate.validate(&source, &target)?;
    let mut transaction = service.begin().map_err(EditorProjectError::from)?;
    let before_generation_sha256 =
        transaction
            .base_generation_sha256()
            .cloned()
            .ok_or_else(|| {
                RetargetAuthoringError::Source(
                    "Import the source and target skeletons before creating a map.".into(),
                )
            })?;
    if transaction.registry().lookup_by_path(&relative).is_some() || source_file.exists() {
        return Err(EditorProjectError::AssetPathExists(relative).into());
    }
    let parent = source_file.parent().expect("asset path has a parent");
    std::fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    if !parent.starts_with(&project_dir) {
        return Err(EditorProjectError::InvalidAssetPath(relative).into());
    }
    let source_file = parent.join(source_file.file_name().expect("asset file name"));
    let after_bytes = candidate.source_bytes().to_vec();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&source_file)?;
    if let Err(error) = file.write_all(&after_bytes).and_then(|_| file.sync_all()) {
        drop(file);
        std::fs::remove_file(&source_file)?;
        return Err(error.into());
    }
    drop(file);
    let asset_id = match transaction.import_file(&source_file) {
        Ok(outcome) => outcome.asset_id,
        Err(error) => {
            restore_source(&source_file, None, &after_bytes)?;
            return Err(EditorProjectError::from(error).into());
        }
    };
    let operation = finish_map_write(
        service,
        state,
        transaction,
        PendingMapWrite {
            project_dir,
            source_file,
            asset_id,
            label: format!("Create retarget map {stem}"),
            before_generation_sha256,
            before_bytes: None,
            after_bytes,
        },
    )?;
    Ok((operation, asset_id))
}
