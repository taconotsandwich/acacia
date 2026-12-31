/// The maps of asset ids by key that `run` builds on this thread.
fn asset_id_map_builds<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let before = paths::ASSET_ID_MAP_BUILDS.with(core::cell::Cell::get);
    let result = run();
    (result, paths::ASSET_ID_MAP_BUILDS.with(core::cell::Cell::get) - before)
}

/// A pipeline that has imported `sources` text files.
fn pipeline_with_imported_sources(sources: usize) -> (crate::test_dir::TestDir, ImportPipeline) {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    for index in 0..sources {
        fs::write(asset_dir.join(format!("source_{index}.txt")), format!("content {index}")).expect("write source");
    }
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
    assert_eq!(pipeline.import_all().expect("first import").len(), sources);
    (asset_dir, pipeline)
}

#[test]
fn an_unchanged_import_builds_the_asset_id_map_once_for_any_number_of_sources() {
    let builds = [2, 9].map(|sources| {
        let (_asset_dir, mut pipeline) = pipeline_with_imported_sources(sources);
        let (unchanged, builds) = asset_id_map_builds(|| pipeline.import_all().expect("unchanged import"));
        assert_eq!(unchanged.len(), sources);
        assert!(unchanged.iter().all(ImportOutcome::is_skipped));
        builds
    });

    assert_eq!(builds, [1, 1]);
}

#[test]
fn the_search_for_stale_assets_builds_the_asset_id_map_once_for_any_number_of_sources() {
    let builds = [2, 9].map(|sources| {
        let (_asset_dir, pipeline) = pipeline_with_imported_sources(sources);
        let (stale, builds) = asset_id_map_builds(|| pipeline.stale_assets().expect("stale assets"));
        assert!(stale.is_empty());
        builds
    });

    assert_eq!(builds, [1, 1]);
}

#[test]
fn the_asset_id_map_of_a_later_import_follows_removed_and_renamed_sources() {
    let (asset_dir, mut pipeline) = pipeline_with_imported_sources(3);
    fs::remove_file(asset_dir.join("source_1.txt")).expect("remove a source");
    fs::rename(asset_dir.join("source_2.txt"), asset_dir.join("renamed.txt")).expect("rename a source");

    let outcomes = pipeline.import_all().expect("import after the removal and the rename");

    let entries = pipeline.registry().all_entries();
    let of_registry: std::collections::BTreeMap<_, _> =
        entries.iter().map(|entry| (entry.key().clone(), entry.id())).collect();
    let map = pipeline.asset_ids_by_key();
    assert_eq!(map, of_registry);
    let sources: Vec<_> = map.keys().map(|key| key.as_str().rsplit('/').next().unwrap().to_owned()).collect();
    assert_eq!(sources, ["renamed.txt", "source_0.txt"]);
    assert_eq!(outcomes.len(), 2);
}
