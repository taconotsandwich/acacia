use super::*;

#[test]
fn fixed_artifacts_are_canonical_and_byte_deterministic() {
    let source_root = workspace_root().unwrap();
    let acceptance = super::super::catalog::test_acceptance_summary();
    let (first_catalog, first_inventory) =
        encode_live_artifacts(&source_root, &acceptance).unwrap();
    let (second_catalog, second_inventory) =
        encode_live_artifacts(&source_root, &acceptance).unwrap();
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
    assert!(
        error.contains(&root_without_manifest.path().display().to_string())
            && error.contains("just verify::formal-acceptance-summary"),
        "{error}"
    );

    let summary = root_without_manifest
        .path()
        .join(ACCEPTANCE_SUMMARY_ARTIFACT);
    std::fs::create_dir_all(summary.parent().unwrap()).unwrap();
    let acceptance = super::super::catalog::test_acceptance_summary();
    std::fs::write(&summary, serde_json::to_vec(&acceptance).unwrap()).unwrap();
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
