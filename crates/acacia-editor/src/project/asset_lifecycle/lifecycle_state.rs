use std::collections::HashSet;
use std::path::Path;

use acacia_asset::registry::{AssetRegistry, RegistryEntry};

use crate::state::AssetLifecycleState;

use super::super::EditorProjectError;
use super::super::paths::{resolve_asset_source_file, source_path_from_registry_path};

#[derive(Clone, Copy)]
pub(super) enum AssetLifecycleScanContext<'a> {
    Fast,
    Full(&'a HashSet<acacia_core::AssetId>),
}

pub(super) fn asset_lifecycle_state(
    project_dir: &Path,
    registry: &AssetRegistry,
    entry: &RegistryEntry,
    import_record: Option<&acacia_asset::ImportRecord>,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<AssetLifecycleState, EditorProjectError> {
    let source_path = source_path_from_registry_path(entry.path());
    if resolve_asset_source_file(project_dir, &source_path)?.is_none() {
        return Ok(AssetLifecycleState::SourceMissing);
    }

    if import_record.is_none() {
        return Ok(AssetLifecycleState::Registered);
    }

    let stale_assets = match scan {
        AssetLifecycleScanContext::Fast => return Ok(AssetLifecycleState::Imported),
        AssetLifecycleScanContext::Full(stale_assets) => stale_assets,
    };
    let source_entry = registry
        .lookup_by_path(&source_path)
        .ok_or_else(|| acacia_asset::AssetRegistryError::NotFound(source_path.clone()))?;
    if source_entry.importer().is_none() {
        return Ok(AssetLifecycleState::ImportStale);
    }
    if stale_assets.contains(&source_entry.id()) {
        return Ok(AssetLifecycleState::ImportStale);
    }

    Ok(AssetLifecycleState::Imported)
}
