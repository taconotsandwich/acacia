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
fn the_requests_of_a_pass_share_its_asset_id_map() {
    let (asset_dir, pipeline) = pipeline_with_imported_sources(2);
    let map = pipeline.asset_ids_by_key();
    for entry in pipeline.registry().all_entries() {
        let source = asset_dir.join(paths::source_path_from_registry_path(entry.path()).unwrap());
        let settings = entry.importer().unwrap().settings().clone();
        let request = pipeline
            .analyze_request(entry.id(), entry.path(), &source, settings, &map)
            .expect("analyze request");
        assert!(Arc::ptr_eq(request.asset_ids_by_key(), &map));
    }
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
    assert_eq!(*map, of_registry);
    let sources: Vec<_> = map.keys().map(|key| key.as_str().rsplit('/').next().unwrap().to_owned()).collect();
    assert_eq!(sources, ["renamed.txt", "source_0.txt"]);
    assert_eq!(outcomes.len(), 2);
}

/// The action keys and the manifest of three sources that import one from the
/// other. The shared action cache and the committed manifests of projects hold
/// these bytes, so they are pinned.
#[test]
fn unchanged_inputs_keep_their_action_keys_and_import_records() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let mut registry_toml = format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n");
    for (index, name) in ["a-root.chain", "b-middle.chain", "c-leaf.chain"].iter().enumerate() {
        fs::write(asset_dir.join(name), name.as_bytes()).expect("write source");
        registry_toml.push_str(&format!(
            "\n[[assets]]\nid = \"00000000-0000-4000-8000-00000000000{index}\"\npath = \"assets/{name}\"\n\
             key = \"project://assets/{name}\"\ntype_name = \"ChainAsset\"\nlabels = []\n\n[assets.importer]\n\
             importer_id = \"test-dependency-chain\"\n\n[assets.importer.settings]\n"
        ));
    }
    let mut store_write = acacia_asset::ProjectImportStore::begin_write(&project_root).expect("begin store write");
    *store_write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&registry_toml).expect("parse registry");
    store_write.commit().expect("commit registry");
    let target =
        acacia_asset::ImportTarget::standard("linux", acacia_asset::ImportRole::Editor).expect("import target");
    let mut pipeline =
        pipeline_with_importer_and_target(&asset_dir, &project_root, target, DependencyChainImporter);
    pipeline.load_state().expect("load registry state");

    let imported = pipeline.import_all().expect("first import");
    assert!(imported.iter().all(|outcome| outcome.executed));

    let keys = ["a-root.chain", "b-middle.chain", "c-leaf.chain"].map(|name| {
        let source_key = acacia_asset::AssetKey::project(format!("assets/{name}")).expect("source key");
        let record = pipeline.manifest().get(&source_key).expect("import record");
        record.action.sha256().to_string()
    });
    let manifest = pipeline.manifest().to_toml().expect("manifest");
    let manifest_digest = acacia_asset::hash_bytes(manifest.as_bytes()).to_string();
    assert_eq!(
        (keys.each_ref().map(String::as_str), manifest_digest.as_str()),
        (
            [
                "816e9a56a0b63b2fbde73f4089a0cbab3d453ec3991fc3ed0ef7af3c3b9937e6",
                "2f5455e20978df4261331cd22d4e4b7c15b5593281b4d0bad10f1863dcca98ba",
                "6fcee7fb75c5c63cf1f64ef0e58ef32e1185c4aea42e728567d12c763ebe4338",
            ],
            "f29062fa5761770eab89afa0b247f5bc5418468edfe6609b98606972564d4ecd",
        ),
        "{manifest}"
    );
    assert!(pipeline.import_all().expect("unchanged import").iter().all(ImportOutcome::is_skipped));
    assert_eq!(pipeline.manifest().to_toml().expect("manifest"), manifest);
}
