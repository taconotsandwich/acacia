/// The bytes of the store's objects that `run` hashes to check them.
fn object_bytes_hashed<T>(pipeline: &mut ImportPipeline, run: impl FnOnce(&mut ImportPipeline) -> T) -> (T, u64) {
    let hashed = |pipeline: &ImportPipeline| {
        let hashes = pipeline.importer_registry.source_hashes();
        hashes.hashed_object_bytes.load(std::sync::atomic::Ordering::Relaxed)
    };
    let before = hashed(pipeline);
    let result = run(pipeline);
    let bytes = hashed(pipeline) - before;
    (result, bytes)
}

/// A project of `a.txt` and `b.txt`, imported and checked once.
fn checked_project() -> (crate::test_dir::TestDir, PathBuf, ImportPipeline) {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().canonicalize().unwrap();
    for name in ["a.txt", "b.txt"] {
        fs::write(asset_dir.join(name), format!("content of {name}")).expect("write source");
    }
    let mut pipeline = later(pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default()));
    assert_eq!(import(&mut pipeline), [true, true]);
    assert_eq!(stale(&mut pipeline), []);
    (asset_dir, project_root, pipeline)
}

/// The id and the object of the source `name`.
fn object_of(project_root: &std::path::Path, name: &str) -> (AssetId, PathBuf) {
    let store = acacia_asset::ProjectImportStore::open(project_root).expect("open store");
    let id = store
        .registry()
        .lookup_by_path(&format!("assets/{name}"))
        .expect("registered source")
        .id();
    let object = store
        .output_path(&acacia_asset::ImportTarget::default(), id)
        .expect("resolve object")
        .expect("published object");
    (id, object)
}

#[test]
fn a_project_without_changes_hashes_no_object_in_this_process_or_the_next() {
    let (asset_dir, project_root, mut pipeline) = checked_project();
    let manifest = pipeline.manifest().to_toml().expect("manifest");
    assert_eq!(object_bytes_hashed(&mut pipeline, stale), (Vec::new(), 0));
    assert_eq!(object_bytes_hashed(&mut pipeline, import), (vec![false, false], 0));

    let mut next = later(pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default()));
    assert_eq!(object_bytes_hashed(&mut next, stale), (Vec::new(), 0));
    assert_eq!(object_bytes_hashed(&mut next, import), (vec![false, false], 0));
    assert_eq!(next.manifest().to_toml().expect("manifest"), manifest);
}

#[test]
fn an_import_of_one_source_hashes_only_the_object_it_wrote() {
    let (asset_dir, _, mut pipeline) = checked_project();
    let source = asset_dir.join("a.txt");
    fs::write(&source, "new content").expect("edit source");
    let (executed, bytes) = object_bytes_hashed(&mut pipeline, |pipeline| {
        let outcome = pipeline.import_file(&source).expect("import");
        pipeline.save_state().expect("commit");
        outcome.executed
    });
    assert_eq!((executed, bytes), (true, "new content".len() as u64));
}

#[test]
fn an_object_corrupted_in_place_is_found_and_rebuilt() {
    let (_asset_dir, project_root, mut pipeline) = checked_project();
    let (id, object) = object_of(&project_root, "a.txt");
    let content = fs::read(&object).expect("read object");
    let mut corrupted = content.clone();
    corrupted[0] ^= 1;
    fs::write(&object, &corrupted).expect("corrupt object");
    // Moves the time as far as a coarse clock may not have.
    let file = fs::File::options().write(true).open(&object).expect("open object");
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .expect("age object");

    assert_eq!(stale(&mut pipeline), [id]);
    let mut executed = import(&mut pipeline);
    executed.sort_unstable();
    assert_eq!(executed, [false, true]);
    assert_eq!(fs::read(&object).expect("read object"), content);
    assert_eq!(stale(&mut pipeline), []);
}

/// Damage below the file system changes no metadata, so the check of the
/// project trusts it. What a build and every reader use does not.
#[test]
fn an_object_corrupted_behind_its_metadata_is_found_by_the_store_a_build_reads() {
    let (_asset_dir, project_root, mut pipeline) = checked_project();
    let (id, object) = object_of(&project_root, "a.txt");
    let mut corrupted = fs::read(&object).expect("read object");
    corrupted[0] ^= 1;
    fs::write(&object, &corrupted).expect("corrupt object");
    pipeline.importer_registry.source_hashes().vouch_for(&project_root, &object);
    assert_eq!(object_bytes_hashed(&mut pipeline, stale), (Vec::new(), 0));

    let store = acacia_asset::ProjectImportStore::open(&project_root).expect("open store");
    let target = pipeline.target.clone();
    let record = store
        .manifest(&target)
        .and_then(|manifest| manifest.get(&acacia_asset::AssetKey::project("assets/a.txt").unwrap()))
        .expect("record");
    assert!(!store.record_outputs_are_valid(record).expect("check record"));
    assert!(store.output_path(&target, id).is_err());
    assert!(store.read_output(&target, id).is_err());
}
