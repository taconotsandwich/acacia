#[derive(Clone)]
struct StoredCacheImport {
    record: acacia_asset::ImportRecord,
    objects: std::collections::BTreeMap<acacia_asset::Sha256Digest, Vec<u8>>,
}

#[derive(Default)]
struct MemoryActionCacheState {
    stored: Option<StoredCacheImport>,
    fetches: usize,
    stores: usize,
    fail_fetch: bool,
    fetch_unavailable: bool,
    fail_store: bool,
    mismatched_result: bool,
    fetch_misses: bool,
}

#[derive(Default)]
struct MemoryActionCache {
    state: std::sync::Mutex<MemoryActionCacheState>,
}

impl MemoryActionCache {
    fn failing_fetch() -> Self {
        Self {
            state: std::sync::Mutex::new(MemoryActionCacheState {
                fail_fetch: true,
                ..MemoryActionCacheState::default()
            }),
        }
    }

    /// A cache whose server answers every fetch with a 503, a transport
    /// failure that says nothing about the content of its entries.
    fn unavailable_fetch() -> Self {
        Self {
            state: std::sync::Mutex::new(MemoryActionCacheState {
                fetch_unavailable: true,
                ..MemoryActionCacheState::default()
            }),
        }
    }

    fn failing_store() -> Self {
        Self {
            state: std::sync::Mutex::new(MemoryActionCacheState {
                fail_store: true,
                ..MemoryActionCacheState::default()
            }),
        }
    }

    fn counts(&self) -> (usize, usize) {
        let state = self.state.lock().expect("memory cache state");
        (state.fetches, state.stores)
    }

    fn mismatch_next_result(&self) {
        self.state
            .lock()
            .expect("memory cache state")
            .mismatched_result = true;
    }

    /// Replaces the stored entry's object with bytes another engine wrote
    /// under the same action identity.
    fn make_stored_entry_stale(&self) {
        let mut state = self.state.lock().expect("memory cache state");
        let stored = state.stored.as_mut().expect("a stored cache entry");
        let stale = b"bytes an older engine wrote".to_vec();
        let digest = acacia_asset::hash_bytes(&stale);
        stored.record.outputs[0].object_sha256 = digest.clone();
        stored.objects = std::collections::BTreeMap::from([(digest, stale)]);
    }

    /// Makes every fetch miss while a store still meets the stored entry,
    /// as when another writer stores it between a fetch and a store.
    fn hide_stored_entry_from_fetch(&self) {
        self.state.lock().expect("memory cache state").fetch_misses = true;
    }
}

impl crate::action_cache::ActionCacheTransport for MemoryActionCache {
    fn fetch(
        &self,
        action: &acacia_asset::ImportActionIdentity,
        _manifest: &acacia_asset::ImportManifest,
        output_dir: &std::path::Path,
    ) -> Result<Option<crate::action_cache::CachedImport>, crate::action_cache::ActionCacheError>
    {
        let (stored, mismatched_result) = {
            let mut state = self.state.lock().expect("memory cache state");
            state.fetches += 1;
            if state.fail_fetch {
                return Err(crate::action_cache::ActionCacheError::InvalidRecord(
                    "forced fetch failure".to_string(),
                ));
            }
            if state.fetch_unavailable {
                return Err(crate::action_cache::ActionCacheError::UnexpectedStatus {
                    operation: "fetch",
                    status: 503,
                });
            }
            if state.fetch_misses {
                return Ok(None);
            }
            (state.stored.clone(), state.mismatched_result)
        };
        let Some(stored) = stored.filter(|stored| stored.record.action == *action) else {
            return Ok(None);
        };

        std::fs::create_dir_all(output_dir).map_err(|source| {
            crate::action_cache::ActionCacheError::Io {
                operation: "create memory cache output directory",
                source,
            }
        })?;
        let mut outputs = Vec::with_capacity(stored.record.outputs.len());
        for (index, output) in stored.record.outputs.iter().enumerate() {
            let bytes = stored.objects.get(&output.object_sha256).ok_or_else(|| {
                crate::action_cache::ActionCacheError::InvalidRecord(
                    "stored object is missing".to_string(),
                )
            })?;
            let output_path = output_dir.join(format!("{}.cache", output.asset_id));
            std::fs::write(&output_path, bytes).map_err(|source| {
                crate::action_cache::ActionCacheError::Io {
                    operation: "write memory cache output",
                    source,
                }
            })?;
            outputs.push(acacia_asset::ImportOutput {
                asset_id: output.asset_id,
                subasset: output.subasset.clone(),
                type_name: if mismatched_result && index == 0 {
                    "MismatchedCacheType".to_string()
                } else {
                    output.type_name.clone()
                },
                output_path: output_path.to_string_lossy().into_owned(),
                dependencies: output.dependencies.clone(),
            });
        }
        Ok(Some(crate::action_cache::CachedImport {
            record: stored.record,
            result: acacia_asset::ImportResult { outputs },
        }))
    }

    fn store(
        &self,
        record: &acacia_asset::ImportRecord,
        output_paths: &[PathBuf],
    ) -> Result<(), crate::action_cache::ActionCacheError> {
        let fail_store = {
            let mut state = self.state.lock().expect("memory cache state");
            state.stores += 1;
            state.fail_store
        };
        if fail_store {
            return Err(crate::action_cache::ActionCacheError::InvalidRecord(
                "forced store failure".to_string(),
            ));
        }
        if record.outputs.len() != output_paths.len() {
            return Err(crate::action_cache::ActionCacheError::ObjectSetMismatch);
        }
        let mut objects = std::collections::BTreeMap::new();
        for (output, path) in record.outputs.iter().zip(output_paths) {
            let actual = acacia_asset::hash_file(path).map_err(|source| {
                crate::action_cache::ActionCacheError::Io {
                    operation: "hash memory cache output",
                    source,
                }
            })?;
            if actual != output.object_sha256 {
                return Err(
                    crate::action_cache::ActionCacheError::ObjectDigestMismatch {
                        expected: output.object_sha256.clone(),
                        actual,
                    },
                );
            }
            let bytes = std::fs::read(path).map_err(|source| {
                crate::action_cache::ActionCacheError::Io {
                    operation: "read memory cache output",
                    source,
                }
            })?;
            objects.entry(output.object_sha256.clone()).or_insert(bytes);
        }
        let candidate = StoredCacheImport {
            record: record.clone(),
            objects,
        };
        let mut state = self.state.lock().expect("memory cache state");
        if state.stored.as_ref().is_some_and(|stored| {
            stored.record != candidate.record || stored.objects != candidate.objects
        }) {
            return Err(
                crate::action_cache::ActionCacheError::ImmutableContentMismatch {
                    resource: "memory action",
                },
            );
        }
        state.stored = Some(candidate);
        Ok(())
    }
}

fn pipeline_with_action_cache(
    asset_dir: &std::path::Path,
    project_root: &std::path::Path,
    action_cache: std::sync::Arc<MemoryActionCache>,
) -> ImportPipeline {
    assert_eq!(asset_dir, project_root.join("assets"));
    ImportPipeline::with_importer_registry(
        project_root,
        fixture_worker_registry(acacia_asset::ImportTarget::default(), ["acacia-core"]),
        Some(action_cache),
    )
}

#[test]
fn configured_cache_miss_executes_and_force_bypasses_fetch() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("forced.txt");
    fs::write(&source, b"forced import").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());

    let first = pipeline.import_file(&source).expect("cache miss import");
    assert!(first.executed);
    assert_eq!(action_cache.counts(), (1, 1));

    let forced = pipeline
        .import_file_with_options(&source, ImportOptions { force: true })
        .expect("forced cache import");
    assert!(forced.executed);
    assert_eq!(action_cache.counts(), (1, 2));

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_store_aligns_canonical_multi_output_paths() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("canonical.multi");
    fs::write(&source, b"multi output").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let registry = fixture_worker_registry(
        acacia_asset::ImportTarget::default(),
        [MultiOutputImporter.package()],
    );
    let mut pipeline =
        ImportPipeline::with_importer_registry(&project_root, registry, Some(action_cache.clone()));

    let imported = pipeline.import_file(&source).expect("multi-output import");
    assert!(imported.executed);
    assert_eq!(imported.artifacts.len(), 2);
    assert_eq!(action_cache.counts(), (1, 1));

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_seeds_and_hits_a_current_local_record() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("seeded.txt");
    fs::write(&source, b"seeded import").expect("write source");

    {
        let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
        assert!(
            pipeline
                .import_file(&source)
                .expect("initial import")
                .executed
        );
        pipeline.save_state().expect("commit initial import");
    }

    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    {
        let mut pipeline =
            pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());
        let seeded = pipeline.import_file(&source).expect("seed action cache");
        assert!(!seeded.executed);
        assert_eq!(action_cache.counts(), (1, 1));
    }
    {
        let mut pipeline =
            pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone());
        let hit = pipeline.import_file(&source).expect("read action cache");
        assert!(!hit.executed);
        assert_eq!(action_cache.counts(), (2, 1));
    }

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_rejects_a_result_that_differs_from_its_record() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("mismatch.txt");
    fs::write(&source, b"cached mismatch").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::default());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone())
        .with_cache_retry(ImportCacheRetry::Off);

    assert!(
        pipeline
            .import_file(&source)
            .expect("initial import")
            .executed
    );
    action_cache.mismatch_next_result();
    let error = pipeline
        .import_file(&source)
        .expect_err("cache result and record mismatch must fail");

    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Evaluation
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidOutput
    );
    assert_eq!(action_cache.counts(), (2, 1));

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_fetch_failure_has_no_execution_fallback() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("unavailable.txt");
    fs::write(&source, b"must not import").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::failing_fetch());
    let mut pipeline = pipeline_with_action_cache(&asset_dir, &project_root, action_cache.clone())
        .with_cache_retry(ImportCacheRetry::Off);

    let error = pipeline
        .import_file(&source)
        .expect_err("cache failure must fail the action");
    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Evaluation
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert_eq!(action_cache.counts(), (1, 0));
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_store_failure_after_worker_has_no_publication_or_retry() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("store-failure.supervisor");
    let completed = source.with_extension("completed");
    fs::write(&source, b"success").expect("write source");
    let action_cache = std::sync::Arc::new(MemoryActionCache::failing_store());
    let registry = fixture_worker_registry(
        acacia_asset::ImportTarget::default(),
        [SupervisorProbeImporter.package()],
    );
    let mut pipeline =
        ImportPipeline::with_importer_registry(&project_root, registry, Some(action_cache.clone()))
            .with_cache_retry(ImportCacheRetry::Off);

    let error = pipeline
        .import_file(&source)
        .expect_err("cache store failure must fail the action");

    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Publication
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert!(error.message().contains("forced store failure"));
    assert_eq!(action_cache.counts(), (1, 1));
    assert!(completed.exists(), "the worker must have executed once");
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());
    drop(pipeline);
    let snapshot =
        acacia_asset::ProjectImportStore::open(&project_root).expect("open rejected import store");
    assert!(snapshot.generation_sha256().is_none());
    assert!(!project_root.join("caches/imports/objects/sha256").exists());

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn configured_cache_seed_store_failure_preserves_local_baseline_without_execution() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let source = asset_dir.join("seed-failure.supervisor");
    let completed = source.with_extension("completed");
    fs::write(&source, b"success").expect("write source");

    let (baseline_entries, baseline_manifest, baseline_generation, asset_id, object_path, bytes) = {
        let mut pipeline =
            pipeline_with_importer(&asset_dir, &project_root, SupervisorProbeImporter);
        let imported = pipeline.import_file(&source).expect("baseline import");
        let generation = pipeline.save_state().expect("commit baseline");
        let object_path = pipeline
            .output_path(imported.asset_id)
            .expect("resolve baseline object")
            .expect("baseline object exists");
        (
            pipeline.registry().all_entries().to_vec(),
            pipeline
                .manifest()
                .to_toml()
                .expect("serialize baseline manifest"),
            generation,
            imported.asset_id,
            object_path.clone(),
            fs::read(&object_path).expect("read baseline object"),
        )
    };
    fs::remove_file(&completed).expect("clear worker completion marker");

    let action_cache = std::sync::Arc::new(MemoryActionCache::failing_store());
    let registry = fixture_worker_registry(
        acacia_asset::ImportTarget::default(),
        [SupervisorProbeImporter.package()],
    );
    let mut pipeline =
        ImportPipeline::with_importer_registry(&project_root, registry, Some(action_cache.clone()))
            .with_cache_retry(ImportCacheRetry::Off);
    let error = pipeline
        .import_file(&source)
        .expect_err("local cache seeding failure must fail the action");

    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Publication
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert_eq!(action_cache.counts(), (1, 1));
    assert!(
        !completed.exists(),
        "local cache seeding must not execute the worker"
    );
    assert_eq!(
        pipeline.registry().all_entries(),
        baseline_entries.as_slice()
    );
    assert_eq!(
        pipeline
            .manifest()
            .to_toml()
            .expect("serialize preserved manifest"),
        baseline_manifest
    );
    assert_eq!(
        pipeline
            .output_path(asset_id)
            .expect("resolve preserved object")
            .expect("preserved object exists"),
        object_path
    );
    assert_eq!(
        fs::read(&object_path).expect("read preserved object"),
        bytes
    );
    drop(pipeline);
    let snapshot =
        acacia_asset::ProjectImportStore::open(&project_root).expect("open preserved import store");
    assert_eq!(snapshot.generation_sha256(), Some(&baseline_generation));

    fs::remove_dir_all(&project_root).ok();
}
