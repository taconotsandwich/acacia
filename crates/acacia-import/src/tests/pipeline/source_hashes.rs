/// `pipeline`, an hour from now, when every file just written has settled.
fn later(pipeline: ImportPipeline) -> ImportPipeline {
    let hour = std::time::Duration::from_secs(3600);
    *pipeline.importer_registry.source_hashes().now.lock().unwrap() = Some(std::time::SystemTime::now() + hour);
    pipeline
}

/// End the transaction as a service does that only looked.
fn end_check(pipeline: &mut ImportPipeline) {
    let (registry, manifest) = (pipeline.registry().clone(), pipeline.manifest().clone());
    pipeline.abort_state(registry, manifest);
}

/// The bytes of sources that `run` hashes.
fn source_bytes_hashed<T>(pipeline: &mut ImportPipeline, run: impl FnOnce(&mut ImportPipeline) -> T) -> (T, u64) {
    let hashed = |pipeline: &ImportPipeline| {
        let hashes = pipeline.importer_registry.source_hashes();
        hashes.hashed_bytes.load(std::sync::atomic::Ordering::Relaxed)
    };
    let before = hashed(pipeline);
    let result = run(pipeline);
    let bytes = hashed(pipeline) - before;
    (result, bytes)
}

fn stale(pipeline: &mut ImportPipeline) -> Vec<AssetId> {
    pipeline.load_state().expect("load state");
    let stale = pipeline.stale_assets().expect("stale assets");
    end_check(pipeline);
    stale
}

fn import(pipeline: &mut ImportPipeline) -> Vec<bool> {
    let outcomes = pipeline.import_all().expect("import");
    pipeline.save_state().expect("commit");
    outcomes.iter().map(|outcome| outcome.executed).collect()
}

#[test]
fn a_project_without_changes_hashes_no_source_in_this_process_or_the_next() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    for name in ["a.txt", "b.txt"] {
        fs::write(asset_dir.join(name), "content").expect("write source");
    }
    let open = || later(pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default()));
    let mut first = open();
    assert_eq!(import(&mut first), [true, true]);
    let manifest = first.manifest().to_toml().expect("manifest");
    assert_eq!(source_bytes_hashed(&mut first, stale), (Vec::new(), 0));
    assert_eq!(source_bytes_hashed(&mut first, import), (vec![false, false], 0));

    let mut next = open();
    assert_eq!(source_bytes_hashed(&mut next, stale), (Vec::new(), 0));
    assert_eq!(source_bytes_hashed(&mut next, import), (vec![false, false], 0));
    assert_eq!(next.manifest().to_toml().expect("manifest"), manifest);
}

#[test]
fn a_check_that_imports_nothing_keeps_the_hashes_it_took() {
    let (asset_dir, mut pipeline) = pipeline_with_imported_sources(2);
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    pipeline.save_state().expect("commit");
    // A slow first import may have kept them already.
    let _ = fs::remove_file(project_root.join("caches/builds/source-hashes"));
    let open = || later(pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default()));
    assert_eq!(source_bytes_hashed(&mut open(), stale), (Vec::new(), 18));
    assert_eq!(source_bytes_hashed(&mut open(), stale), (Vec::new(), 0));
}

#[test]
fn a_touched_source_is_hashed_once_and_not_imported_again() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let source = asset_dir.join("a.txt");
    fs::write(&source, "content").expect("write source");
    let mut pipeline = later(pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default()));
    import(&mut pipeline);
    let manifest = pipeline.manifest().to_toml().expect("manifest");

    let file = fs::File::options().write(true).open(&source).expect("open source");
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .expect("touch source");
    assert_eq!(source_bytes_hashed(&mut pipeline, import), (vec![false], 7));
    assert_eq!(source_bytes_hashed(&mut pipeline, stale), (Vec::new(), 0));
    assert_eq!(pipeline.manifest().to_toml().expect("manifest"), manifest);
}

#[test]
fn the_import_that_prunes_a_deleted_source_drops_its_hash() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    for name in ["a.txt", "b.txt"] {
        fs::write(asset_dir.join(name), "content").expect("write source");
    }
    let mut pipeline = later(pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default()));
    import(&mut pipeline);
    fs::remove_file(asset_dir.join("a.txt")).expect("delete source");
    assert_eq!(source_bytes_hashed(&mut pipeline, import), (vec![false], 0));
    let kept = fs::read_to_string(project_root.join("caches/builds/source-hashes")).expect("kept hashes");
    assert!(kept.contains("b.txt") && !kept.contains("a.txt"), "{kept}");
}

#[test]
fn a_changed_or_missing_sidecar_is_found_and_an_unchanged_one_is_not_hashed() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let sidecar = asset_dir.join("hero.sidecared.sidecar");
    fs::write(asset_dir.join("hero.sidecared"), "source").expect("write source");
    fs::write(&sidecar, "sidecar").expect("write sidecar");
    let mut pipeline = later(pipeline_with_importer(&asset_dir, &project_root, SidecarAwareImporter));
    assert_eq!(import(&mut pipeline), [true]);
    assert_eq!(source_bytes_hashed(&mut pipeline, stale), (Vec::new(), 0));

    fs::write(&sidecar, "changed").expect("change sidecar");
    let file = fs::File::options().write(true).open(&sidecar).expect("open sidecar");
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .expect("age sidecar");
    let (found, bytes) = source_bytes_hashed(&mut pipeline, stale);
    assert_eq!((found.len(), bytes), (1, 7), "only the sidecar is hashed");
    assert_eq!(import(&mut pipeline), [true]);

    fs::remove_file(&sidecar).expect("remove sidecar");
    let (found, bytes) = source_bytes_hashed(&mut pipeline, stale);
    assert_eq!((found.len(), bytes), (1, 0));
    let kept = fs::read_to_string(project_root.join("caches/builds/source-hashes")).expect("kept hashes");
    assert!(kept.contains("hero.sidecared\"") && !kept.contains("hero.sidecared.sidecar"), "{kept}");
}
