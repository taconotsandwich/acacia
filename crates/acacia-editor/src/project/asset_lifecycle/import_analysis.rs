use std::collections::BTreeMap;
use std::path::Path;

use acacia_asset::{
    registry::AssetRegistry, AssetKey, ImportAnalyzeRequest, ImportTarget, ImporterSettings,
};

use super::EditorProjectError;

pub(super) fn project_analyze_request(
    project_dir: &Path,
    registry: &AssetRegistry,
    registry_path: &str,
    source_file: &Path,
    settings: ImporterSettings,
    target: ImportTarget,
) -> Result<ImportAnalyzeRequest, EditorProjectError> {
    if source_file.symlink_metadata()?.file_type().is_symlink() {
        return Err(EditorProjectError::InvalidAssetPath(
            registry_path.to_owned(),
        ));
    }
    let source_entry = registry.lookup_by_path(registry_path).ok_or_else(|| {
        EditorProjectError::AssetRegistry(acacia_asset::AssetRegistryError::Import(format!(
            "import source `{registry_path}` is missing from the project registry"
        )))
    })?;
    let source_key = source_entry.key().clone();
    let asset_ids_by_key = registry
        .all_entries()
        .iter()
        .map(|entry| (entry.key().clone(), entry.id()))
        .collect::<BTreeMap<AssetKey, _>>();
    let source_file = source_file.canonicalize()?;
    let asset_root = project_dir.join("assets").canonicalize()?;
    Ok(ImportAnalyzeRequest::new(
        source_entry.id(),
        source_key,
        source_file.to_string_lossy(),
        asset_root.to_string_lossy(),
        settings,
        target,
        asset_ids_by_key,
    )
    .map_err(acacia_asset::AssetRegistryError::from)?)
}
