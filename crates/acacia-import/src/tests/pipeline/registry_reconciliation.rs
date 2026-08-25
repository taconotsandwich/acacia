#[test]
fn skipped_import_reconciles_registry_with_current_manifest() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("hero.shrink");
    fs::write(&source_path, "with-siblings").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, ShrinkingOutputImporter);
    let primary_id = pipeline
        .import_file(&source_path)
        .expect("initial import")
        .asset_id;
    let source_key = pipeline
        .manifest()
        .record_for_output(primary_id)
        .expect("initial import record")
        .action
        .primary()
        .source_key()
        .clone();
    let a_id = pipeline
        .registry()
        .lookup_by_path("assets/hero.shrink#a")
        .expect("subasset a registry entry")
        .id();
    let b_id = pipeline
        .registry()
        .lookup_by_path("assets/hero.shrink#b")
        .expect("subasset b registry entry")
        .id();

    let mut current_record = pipeline
        .manifest()
        .get(&source_key)
        .expect("current import record")
        .clone();
    current_record
        .outputs
        .retain(|output| output.asset_id != b_id);
    pipeline
        .manifest
        .upsert(current_record)
        .expect("replace current import record");
    assert!(pipeline.manifest().output(a_id).is_some());
    assert!(pipeline.manifest().output(b_id).is_none());
    assert!(pipeline.registry().lookup(b_id).is_some());

    let outcome = pipeline
        .import_file(&source_path)
        .expect("skip current import");

    assert!(!outcome.executed, "current import must remain a skip");
    assert!(
        outcome
            .artifacts
            .iter()
            .all(|artifact| artifact.kind == ArtifactChangeKind::Unchanged),
        "skip artifacts must remain unchanged"
    );
    assert!(pipeline.registry().lookup(a_id).is_some());
    assert!(
        pipeline.registry().lookup(b_id).is_none(),
        "registry subassets absent from the current manifest must be pruned"
    );

    fs::remove_dir_all(&project_root).ok();
}
