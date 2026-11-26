#[test]
fn fresh_write_collects_orphan_object_and_preserves_retained_output() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("retained.txt");
    fs::write(&source, b"retained object").expect("write retained source");

    let (asset_id, retained_path, retained_bytes) = {
        let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
        let imported = pipeline
            .import_file(&source)
            .expect("import retained source");
        pipeline.save_state().expect("commit retained generation");
        let retained_path = pipeline
            .output_path(imported.asset_id)
            .expect("resolve retained output")
            .expect("retained output exists");
        let retained_bytes = fs::read(&retained_path).expect("read retained output");
        (imported.asset_id, retained_path, retained_bytes)
    };

    let orphan_bytes = b"unreferenced object";
    let orphan_sha256 = acacia_asset::hash_bytes(orphan_bytes);
    let orphan_path = project_root
        .join("caches/imports/objects/sha256")
        .join(&orphan_sha256.as_str()[..2])
        .join(orphan_sha256.as_str());
    fs::create_dir_all(orphan_path.parent().expect("orphan object prefix"))
        .expect("create orphan object prefix");
    fs::write(&orphan_path, orphan_bytes).expect("write orphan object");
    assert!(orphan_path.exists());

    {
        let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
        pipeline
            .load_state()
            .expect("begin fresh write transaction");

        assert!(!orphan_path.exists());
        let resolved = pipeline
            .output_path(asset_id)
            .expect("resolve retained output after collection")
            .expect("retained output remains published");
        assert_eq!(resolved, retained_path);
        assert_eq!(
            fs::read(&resolved).expect("read retained output after collection"),
            retained_bytes
        );
    }

    fs::remove_dir_all(&project_root).ok();
}
