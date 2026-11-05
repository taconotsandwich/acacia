use std::{
    io::Write,
    path::{Path, PathBuf},
};

use acacia_validation::acceptance_summary::AcceptanceSummary;

use acacia_dev_support::{
    workspace_artifacts::{ArtifactKind, require_produced, resolve_workspace_path},
    workspace_root,
};

use acacia_dev_catalog::step_catalog::catalog_steps;

use super::{
    artifacts::{ACCEPTANCE_SUMMARY_ARTIFACT, FORMAL_CATALOG_ARTIFACT, FORMAL_INVENTORY_ARTIFACT},
    bindings::catalog_evidence_records,
    catalog::live_catalog_with_summary,
    inventory::live_completeness_inventory_at_root,
};

pub(crate) fn materialize(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err(
            "formal-materialize accepts no paths; its two target artifacts are fixed".to_owned(),
        );
    }
    let root = workspace_root()?;
    materialize_at_root(&root)
}

fn materialize_at_root(root: &Path) -> Result<(), String> {
    let acceptance = read_acceptance_summary(root)?;
    let (catalog, inventory) = encode_live_artifacts(root, &acceptance)?;
    persist_artifacts(root, catalog.as_bytes(), inventory.as_bytes())?;
    for artifact in [FORMAL_CATALOG_ARTIFACT, FORMAL_INVENTORY_ARTIFACT] {
        require_produced(root, artifact, ArtifactKind::File)?;
    }
    Ok(())
}

/// The summary of the reviewed acceptance corpus that
/// `just verify::formal-acceptance-summary` exported under `root`.
fn read_acceptance_summary(root: &Path) -> Result<AcceptanceSummary, String> {
    let path = resolve_workspace_path(root, ACCEPTANCE_SUMMARY_ARTIFACT)?;
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "acceptance summary {} is missing; run `just verify::formal-acceptance-summary`",
                path.display()
            ));
        }
        Err(error) => {
            return Err(format!(
                "read acceptance summary {}: {error}",
                path.display()
            ));
        }
    };
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse acceptance summary {}: {error}", path.display()))
}

fn encode_live_artifacts(
    root: &Path,
    acceptance: &AcceptanceSummary,
) -> Result<(String, String), String> {
    let inventory = live_completeness_inventory_at_root(root, acceptance)?
        .encode_json()
        .map_err(|error| format!("encode live completeness inventory: {error}"))?;
    let records = catalog_evidence_records(&catalog_steps(root)?)?;
    let catalog = live_catalog_with_summary(records, acceptance)?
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
        Err(error) => Err(format!(
            "remove stale formal artifact {}: {error}",
            path.display()
        )),
    }
}

fn artifact_paths(root: &Path) -> Result<(PathBuf, PathBuf), String> {
    let catalog = resolve_workspace_path(root, FORMAL_CATALOG_ARTIFACT)?;
    let inventory = resolve_workspace_path(root, FORMAL_INVENTORY_ARTIFACT)?;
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
    std::fs::create_dir_all(parent).map_err(|error| {
        format!(
            "create formal artifact directory {}: {error}",
            parent.display()
        )
    })?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|error| {
        format!(
            "create temporary formal artifact in {}: {error}",
            parent.display()
        )
    })?;
    temporary.write_all(bytes).map_err(|error| {
        format!(
            "write temporary formal artifact for {}: {error}",
            path.display()
        )
    })?;
    temporary.as_file().sync_all().map_err(|error| {
        format!(
            "sync temporary formal artifact for {}: {error}",
            path.display()
        )
    })?;
    temporary.persist(path).map_err(|error| {
        format!(
            "persist formal artifact {}: {}",
            path.display(),
            error.error
        )
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/formal/materialize/mod.rs"]
mod tests;
