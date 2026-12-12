use acacia_project::manifest::ImportCacheRetry;

#[test]
fn configured_cache_fetch_failure_clears_the_entry_and_imports_from_source() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("unreadable.txt");
    fs::write(&source, b"imports from source").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::failing_fetch());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());

    let imported = pipeline.import_file(&source).expect("retry from source");

    assert!(imported.executed);
    assert_eq!(action_cache.counts(), (1, 0), "the retry bypasses the shared cache");
    let retried = &pipeline.last_report().retried;
    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].source_path, "assets/unreadable.txt");
    assert_eq!(
        retried[0].first_attempt.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert!(retried[0].first_attempt.message().contains("forced fetch failure"));

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_fetch_transport_failure_fails_without_a_retry() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("offline.txt");
    fs::write(&source, b"imports from source").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::unavailable_fetch());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());

    let error = pipeline
        .import_file(&source)
        .expect_err("an unreachable cache fails the action");

    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert!(error.message().contains("unexpected HTTP status 503"), "{error}");
    assert!(error.first_attempt().is_none(), "nothing was cleared and retried");
    assert_eq!(action_cache.counts(), (1, 0));
    assert!(pipeline.manifest().is_empty());

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_mismatched_hit_clears_the_entry_and_imports_from_source() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("mismatch.txt");
    fs::write(&source, b"cached mismatch").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());
    assert!(pipeline.import_file(&source).expect("initial import").executed);
    assert!(pipeline.last_report().retried.is_empty());

    action_cache.mismatch_next_result();
    let imported = pipeline.import_file(&source).expect("retry from source");

    assert!(imported.executed);
    assert_eq!(action_cache.counts(), (2, 1), "the retry neither fetches nor stores");
    let retried = &pipeline.last_report().retried;
    assert_eq!(retried.len(), 1);
    assert_eq!(
        retried[0].first_attempt.phase(),
        acacia_import_protocol::ImportFailurePhase::Evaluation
    );
    assert_eq!(
        retried[0].first_attempt.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidOutput
    );

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_store_beside_a_stale_entry_clears_it_and_imports_from_source() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("stale.txt");
    fs::write(&source, b"current bytes").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());
    let first = pipeline.import_file(&source).expect("initial import");
    action_cache.make_stored_entry_stale();

    let forced = pipeline
        .import_file_with_options(&source, ImportOptions { force: true })
        .expect("retry from source");

    assert!(forced.executed);
    assert_eq!(action_cache.counts(), (1, 2), "the retry does not store again");
    assert_eq!(
        fs::read(resolved_output_path(&pipeline, first.asset_id)).expect("read published object"),
        b"current bytes"
    );
    let retried = &pipeline.last_report().retried;
    assert_eq!(retried.len(), 1);
    assert!(
        retried[0]
            .first_attempt
            .message()
            .contains("already exists with different content")
    );

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_seed_beside_a_stale_entry_clears_it_and_imports_from_source() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("seed.txt");
    fs::write(&source, b"current bytes").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());
    let first = pipeline.import_file(&source).expect("initial import");
    action_cache.make_stored_entry_stale();
    action_cache.hide_stored_entry_from_fetch();

    let seeded = pipeline.import_file(&source).expect("retry from source");

    assert!(seeded.executed, "the cleared entry is imported from source");
    assert_eq!(action_cache.counts(), (2, 2), "the retry neither fetches nor stores");
    assert_eq!(
        fs::read(resolved_output_path(&pipeline, first.asset_id)).expect("read published object"),
        b"current bytes"
    );
    let retried = &pipeline.last_report().retried;
    assert_eq!(retried.len(), 1);
    assert!(
        retried[0]
            .first_attempt
            .message()
            .contains("already exists with different content")
    );

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_store_beside_a_stale_entry_fails_when_retry_is_off() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("stale.txt");
    fs::write(&source, b"current bytes").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone())
        .with_cache_retry(ImportCacheRetry::Off);
    pipeline.import_file(&source).expect("initial import");
    let manifest = pipeline.manifest().to_toml().expect("serialize manifest");
    action_cache.make_stored_entry_stale();

    let error = pipeline
        .import_file_with_options(&source, ImportOptions { force: true })
        .expect_err("a store beside a stale entry fails");

    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Publication
    );
    assert!(error.first_attempt().is_none());
    assert_eq!(action_cache.counts(), (1, 2));
    assert_eq!(
        pipeline.manifest().to_toml().expect("serialize kept manifest"),
        manifest
    );

    fs::remove_dir_all(&project_root).ok();
}

/// A project of `leaf.fmt`, `lone.fmt`, `root.fmt`, which reads the leaf's
/// object, and `twin.fmt`, whose object is the leaf's, imported and
/// committed in format `v1`.
fn stale_format_project() -> (PathBuf, PathBuf) {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    fs::write(asset_dir.join("leaf.fmt"), b"leaf").expect("write leaf");
    fs::write(asset_dir.join("lone.fmt"), b"lone").expect("write lone");
    fs::write(asset_dir.join("root.fmt"), b"root").expect("write root");
    fs::write(asset_dir.join("twin.fmt"), b"leaf").expect("write twin");
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, StaleFormatImporter);
    pipeline.import_all().expect("import in format v1");
    pipeline.save_state().expect("commit format v1");
    fs::remove_file(project_root.join("stale-format-runs")).expect("clear the run log");
    (asset_dir, project_root)
}

fn stale_format_runs(project_root: &std::path::Path) -> Vec<String> {
    fs::read_to_string(project_root.join("stale-format-runs"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn published_id(pipeline: &ImportPipeline, name: &str) -> acacia_core::AssetId {
    pipeline
        .registry()
        .lookup_by_path(&format!("assets/{name}"))
        .expect("registered source")
        .id()
}

fn published_bytes(pipeline: &ImportPipeline, name: &str) -> Vec<u8> {
    fs::read(resolved_output_path(pipeline, published_id(pipeline, name))).expect("read published object")
}

fn published_record(pipeline: &ImportPipeline, name: &str) -> acacia_asset::ImportRecord {
    pipeline
        .manifest()
        .record_for_output(published_id(pipeline, name))
        .expect("published record")
        .clone()
}

fn committed_record(project_root: &std::path::Path, name: &str) -> acacia_asset::ImportRecord {
    let store = acacia_asset::ProjectImportStore::open(project_root).expect("open import store");
    let id = store
        .registry()
        .lookup_by_path(&format!("assets/{name}"))
        .expect("registered source")
        .id();
    store
        .manifest(&acacia_asset::ImportTarget::default())
        .and_then(|manifest| manifest.record_for_output(id))
        .expect("committed record")
        .clone()
}

#[test]
fn dependency_written_in_an_older_format_is_imported_again_once() {
    let (asset_dir, project_root) = stale_format_project();
    fs::write(project_root.join("stale-format"), b"v2").expect("switch format");
    fs::write(asset_dir.join("root.fmt"), b"root edited").expect("edit root");
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, StaleFormatImporter);
    let untouched = ["lone.fmt", "twin.fmt"].map(|name| committed_record(&project_root, name));

    let outcomes = pipeline.import_all().expect("retry the stale leaf");

    assert_eq!(stale_format_runs(&project_root), ["root.fmt", "leaf.fmt", "root.fmt"]);
    assert!(action_executed(&outcomes, "leaf.fmt"));
    assert!(action_executed(&outcomes, "root.fmt"));
    assert!(!action_executed(&outcomes, "lone.fmt"));
    assert_eq!(published_bytes(&pipeline, "leaf.fmt"), b"v2:leaf");
    assert_eq!(
        published_bytes(&pipeline, "root.fmt"),
        b"v2:root edited<v2:leaf"
    );
    assert_eq!(
        ["lone.fmt", "twin.fmt"].map(|name| published_record(&pipeline, name)),
        untouched,
        "a source no failure read keeps its entry"
    );
    assert_eq!(published_bytes(&pipeline, "lone.fmt"), b"v1:lone");
    assert_eq!(
        published_bytes(&pipeline, "twin.fmt"),
        b"v1:leaf",
        "an object the cleared entry shared stays"
    );
    let retried = &pipeline.last_report().retried;
    assert_eq!(
        retried
            .iter()
            .map(|retried| retried.source_path.as_str())
            .collect::<Vec<_>>(),
        ["assets/leaf.fmt", "assets/root.fmt"]
    );
    assert!(
        retried
            .iter()
            .all(|retried| retried.first_attempt.message().contains("leaf object is not in format v2"))
    );

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn dependency_written_in_an_older_format_fails_when_retry_is_off() {
    let (asset_dir, project_root) = stale_format_project();
    fs::write(project_root.join("stale-format"), b"v2").expect("switch format");
    fs::write(asset_dir.join("root.fmt"), b"root edited").expect("edit root");
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, StaleFormatImporter)
        .with_cache_retry(ImportCacheRetry::Off);

    let error = pipeline.import_all().expect_err("the stale leaf fails its reader");

    assert!(error.message().contains("leaf object is not in format v2"));
    assert!(error.first_attempt().is_none());
    assert_eq!(stale_format_runs(&project_root), ["root.fmt"]);
    assert_eq!(published_bytes(&pipeline, "leaf.fmt"), b"v1:leaf");

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn source_failing_on_its_own_runs_twice_and_reports_both_attempts() {
    let (asset_dir, project_root) = stale_format_project();
    fs::write(asset_dir.join("root.fmt"), b"root broken").expect("break root");
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, StaleFormatImporter);

    let error = pipeline.import_all().expect_err("a broken source fails");

    assert_eq!(stale_format_runs(&project_root), ["root.fmt", "leaf.fmt", "root.fmt"]);
    assert!(error.message().contains("root.fmt is broken"));
    let first = error.first_attempt().expect("the first attempt is reported");
    assert!(first.message().contains("root.fmt is broken"));
    assert!(first.first_attempt().is_none());
    assert!(error.to_string().contains("its import cache was cleared"));
    assert_eq!(published_bytes(&pipeline, "leaf.fmt"), b"v1:leaf");

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn dependency_reader_timing_out_runs_once() {
    let (asset_dir, project_root) = stale_format_project();
    fs::write(asset_dir.join("root.fmt"), b"root block").expect("block root");
    let config = crate::worker::WorkerPoolConfig::new(
        std::num::NonZeroUsize::MIN,
        std::time::Duration::from_secs(5),
        std::time::Duration::from_secs(5),
        std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(1),
    )
    .expect("pool config");
    let mut pipeline = pipeline_with_packages_and_config(
        &asset_dir,
        &project_root,
        acacia_asset::ImportTarget::default(),
        [StaleFormatImporter.package()],
        config,
    );

    let error = pipeline.import_all().expect_err("a blocked import times out");

    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::TimedOut
    );
    assert!(error.first_attempt().is_none(), "nothing was cleared and retried");
    assert_eq!(stale_format_runs(&project_root), ["root.fmt"]);
    assert_eq!(published_bytes(&pipeline, "leaf.fmt"), b"v1:leaf");

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn source_failing_without_reading_a_cache_entry_runs_once() {
    let (asset_dir, project_root) = stale_format_project();
    fs::write(asset_dir.join("lone.fmt"), b"lone broken").expect("break lone");
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, StaleFormatImporter);

    let error = pipeline.import_all().expect_err("a broken source fails");

    assert_eq!(stale_format_runs(&project_root), ["lone.fmt"]);
    assert!(error.message().contains("lone.fmt is broken"));
    assert!(error.first_attempt().is_none());

    fs::remove_dir_all(&project_root).ok();
}
