use std::collections::BTreeMap;
use std::path::Path;

use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportTarget, ImporterSettings};

use super::{read_asset_registry, EditorProjectError};

pub(super) fn project_analyze_request(
    project_dir: &Path,
    registry_path: &str,
    source_file: &Path,
    settings: ImporterSettings,
    target: ImportTarget,
) -> Result<ImportAnalyzeRequest, EditorProjectError> {
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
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
    Ok(ImportAnalyzeRequest::new(
        source_entry.id(),
        source_key,
        source_file.to_string_lossy(),
        project_dir.join("assets").to_string_lossy(),
        settings,
        target,
        asset_ids_by_key,
    )
    .map_err(acacia_asset::AssetRegistryError::from)?)
}
