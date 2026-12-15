use std::{
    io::Write,
    path::{Path, PathBuf},
};

use acacia_dev_support::{
    workspace_artifacts::{ArtifactKind, require_produced, resolve_workspace_path},
    workspace_root,
};

use acacia_dev_catalog::step_catalog::full_catalog_steps;

use super::{
    artifacts::{FORMAL_CATALOG_ARTIFACT, FORMAL_INVENTORY_ARTIFACT},
    bindings::catalog_evidence_records,
    catalog::catalog_from_records,
    inventory::live_completeness_inventory_at_root,
};

pub(crate) fn materialize(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("formal-materialize accepts no paths; its two target artifacts are fixed".to_owned());
    }
    let root = workspace_root().map_err(|error| error.to_string())?;
    materialize_at_root(&root)
}

fn materialize_at_root(root: &Path) -> Result<(), String> {
    let (catalog, inventory) = encode_live_artifacts(root)?;
    persist_artifacts(root, catalog.as_bytes(), inventory.as_bytes())?;
    for artifact in [FORMAL_CATALOG_ARTIFACT, FORMAL_INVENTORY_ARTIFACT] {
        require_produced(root, artifact, ArtifactKind::File).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn encode_live_artifacts(root: &Path) -> Result<(String, String), String> {
    let inventory = live_completeness_inventory_at_root(root)?
        .encode_json()
        .map_err(|error| format!("encode live completeness inventory: {error}"))?;
    let steps = full_catalog_steps(root).map_err(|error| error.to_string())?;
    let records = catalog_evidence_records(&steps)?;
    let catalog = catalog_from_records(records)?
        .encode_json()
        .map_err(|error| format!("encode live formal catalog: {error}"))?;
    Ok((catalog, inventory))
}

fn persist_artifacts(root: &Path, catalog: &[u8], inventory: &[u8]) -> Result<(), String> {
    let (catalog_path, inventory_path) = artifact_paths(root)?;
    replace_artifact_pair(&catalog_path, catalog, &inventory_path, inventory, persist)
}

fn replace_artifact_pair(
    catalog_path: &Path,
    catalog: &[u8],
    inventory_path: &Path,
    inventory: &[u8],
    mut writer: impl FnMut(&Path, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    clear_artifact_pair(catalog_path, inventory_path)?;
    let result = writer(catalog_path, catalog).and_then(|()| writer(inventory_path, inventory));
    if let Err(error) = result {
        return match clear_artifact_pair(catalog_path, inventory_path) {
            Ok(()) => Err(error),
            Err(cleanup) => Err(format!(
                "{error}; cleanup of the incomplete formal artifact pair also failed: {cleanup}"
            )),
        };
    }
    Ok(())
}

fn clear_artifact_pair(catalog_path: &Path, inventory_path: &Path) -> Result<(), String> {
    clear_artifact(catalog_path)?;
    clear_artifact(inventory_path)
}

fn clear_artifact(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove stale formal artifact {}: {error}", path.display())),
    }
}

fn artifact_paths(root: &Path) -> Result<(PathBuf, PathBuf), String> {
    let catalog = resolve_workspace_path(root, FORMAL_CATALOG_ARTIFACT).map_err(|error| error.to_string())?;
    let inventory = resolve_workspace_path(root, FORMAL_INVENTORY_ARTIFACT).map_err(|error| error.to_string())?;
    if catalog
        .to_string_lossy()
        .eq_ignore_ascii_case(&inventory.to_string_lossy())
    {
        return Err("formal catalog and inventory artifact paths must differ".to_owned());
    }
    Ok((catalog, inventory))
}

fn persist(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("formal artifact has no parent: {}", path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("create formal artifact directory {}: {error}", parent.display()))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("create temporary formal artifact in {}: {error}", parent.display()))?;
    temporary
        .write_all(bytes)
        .map_err(|error| format!("write temporary formal artifact for {}: {error}", path.display()))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| format!("sync temporary formal artifact for {}: {error}", path.display()))?;
    temporary
        .persist(path)
        .map_err(|error| format!("persist formal artifact {}: {}", path.display(), error.error))?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/formal/materialize/mod.rs"]
mod tests;
