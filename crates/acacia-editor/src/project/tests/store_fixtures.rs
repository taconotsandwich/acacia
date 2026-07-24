fn write_test_registry(
    project_dir: &std::path::Path,
    registry: &acacia_asset::AssetRegistry,
) -> acacia_asset::ProjectImportStore {
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    *write.registry_mut() = registry.clone();
    write.commit().unwrap()
}

fn read_test_registry(project_dir: &std::path::Path) -> acacia_asset::AssetRegistry {
    acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .registry()
        .clone()
}

fn publish_test_import_record(
    project_dir: &std::path::Path,
    target: &acacia_asset::ImportTarget,
    mut record: acacia_asset::ImportRecord,
    artifacts: &[(&str, &[u8])],
) -> acacia_asset::ProjectImportStore {
    assert_eq!(record.outputs.len(), artifacts.len());
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    let savepoint = write.begin_savepoint(target).unwrap();
    let staged = artifacts
        .iter()
        .map(|(name, contents)| {
            let path = savepoint.output_dir().join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, contents).unwrap();
            path
        })
        .collect::<Vec<_>>();
    let prepared = savepoint.prepare(&staged).unwrap();
    for (output, prepared_output) in record.outputs.iter_mut().zip(prepared.outputs()) {
        output.output_path = prepared_output.store_path().to_owned();
        output.output_hash = prepared_output.sha256().to_owned();
    }
    write.manifest_mut(target).upsert(record).unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap()
}
