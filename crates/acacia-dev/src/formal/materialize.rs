use std::{
    io::Write,
    path::{Path, PathBuf},
};

use crate::{verify::resolve_workspace_path, workspace_root};

use super::{
    artifacts::{FORMAL_CATALOG_ARTIFACT, FORMAL_INVENTORY_ARTIFACT},
    catalog::live_catalog,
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
    let (catalog, inventory) = encode_live_artifacts(root)?;
    persist_artifacts(root, catalog.as_bytes(), inventory.as_bytes())
}

fn encode_live_artifacts(root: &Path) -> Result<(String, String), String> {
    let catalog = live_catalog()?
        .encode_json()
        .map_err(|error| format!("encode live formal catalog: {error}"))?;
    let inventory = live_completeness_inventory_at_root(root)?
        .encode_json()
        .map_err(|error| format!("encode live completeness inventory: {error}"))?;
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
mod tests {
    use super::*;

    #[test]
    fn fixed_artifacts_are_canonical_and_byte_deterministic() {
        let source_root = workspace_root().unwrap();
        let (first_catalog, first_inventory) = encode_live_artifacts(&source_root).unwrap();
        let (second_catalog, second_inventory) = encode_live_artifacts(&source_root).unwrap();
        assert_eq!(first_catalog, second_catalog);
        assert_eq!(first_inventory, second_inventory);

        let first = tempfile::tempdir().unwrap();
        persist_artifacts(
            first.path(),
            first_catalog.as_bytes(),
            first_inventory.as_bytes(),
        )
        .unwrap();
        let (first_catalog_path, first_inventory_path) = artifact_paths(first.path()).unwrap();
        let first_catalog_bytes = std::fs::read(first_catalog_path).unwrap();
        let first_inventory_bytes = std::fs::read(first_inventory_path).unwrap();
        acacia_validation::ValidationCatalog::parse_json(
            std::str::from_utf8(&first_catalog_bytes).unwrap(),
        )
        .unwrap();
        acacia_validation::CompletenessInventory::parse_json(
            std::str::from_utf8(&first_inventory_bytes).unwrap(),
        )
        .unwrap();

        let second = tempfile::tempdir().unwrap();
        persist_artifacts(
            second.path(),
            second_catalog.as_bytes(),
            second_inventory.as_bytes(),
        )
        .unwrap();
        let (second_catalog_path, second_inventory_path) = artifact_paths(second.path()).unwrap();
        assert_eq!(
            first_catalog_bytes,
            std::fs::read(second_catalog_path).unwrap()
        );
        assert_eq!(
            first_inventory_bytes,
            std::fs::read(second_inventory_path).unwrap()
        );
    }

    #[test]
    fn materialization_uses_one_workspace_for_metadata_and_output() {
        let root_without_manifest = tempfile::tempdir().unwrap();
        let error = materialize_at_root(root_without_manifest.path()).unwrap_err();
        assert!(error.contains("read Cargo workspace metadata"), "{error}");
    }

    #[test]
    fn failed_second_write_removes_the_entire_artifact_pair() {
        let root = tempfile::tempdir().unwrap();
        let catalog_path = root.path().join("catalog.json");
        let inventory_path = root.path().join("inventory.json");
        std::fs::write(&catalog_path, b"old catalog").unwrap();
        std::fs::write(&inventory_path, b"old inventory").unwrap();
        let mut writes = 0;

        let error = replace_artifact_pair(
            &catalog_path,
            b"new catalog",
            &inventory_path,
            b"new inventory",
            |path, bytes| {
                writes += 1;
                if writes == 2 {
                    Err("injected inventory persistence failure".to_owned())
                } else {
                    std::fs::write(path, bytes)
                        .map_err(|error| format!("write {}: {error}", path.display()))
                }
            },
        )
        .unwrap_err();

        assert!(error.contains("injected inventory persistence failure"));
        assert!(!catalog_path.exists());
        assert!(!inventory_path.exists());
    }
}
