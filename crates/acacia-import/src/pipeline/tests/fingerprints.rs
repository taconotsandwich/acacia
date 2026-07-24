#[test]
fn reimport_triggered_when_sidecar_changes() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("with.sidecared");
    fs::write(&source_path, b"primary content").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, SidecarAwareImporter);

    pipeline.import_all().expect("first import");
    let fp_no_sidecar = pipeline
        .manifest()
        .get("assets/with.sidecared")
        .expect("record")
        .input_fingerprint
        .clone();

    // Adding the sidecar must trigger a reimport without modifying the
    // primary source.
    let sidecar_path = source_path.with_extension("sidecared.sidecar");
    fs::write(&sidecar_path, b"sidecar v1").expect("write sidecar");

    pipeline.import_all().expect("second import");
    let fp_with_sidecar = pipeline
        .manifest()
        .get("assets/with.sidecared")
        .expect("record after sidecar")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_no_sidecar, fp_with_sidecar,
        "creating a sidecar must change the fingerprint"
    );

    // Editing the sidecar must trigger another reimport.
    fs::write(&sidecar_path, b"updated sidecar").expect("update sidecar");
    pipeline.import_all().expect("third import");
    let fp_after_edit = pipeline
        .manifest()
        .get("assets/with.sidecared")
        .expect("record after sidecar edit")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_with_sidecar, fp_after_edit,
        "editing the sidecar must change the fingerprint"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn two_targets_reuse_the_same_object_for_identical_output() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    fs::create_dir_all(&asset_dir).expect("create asset directory");

    let source_path = asset_dir.join("shared.txt");
    fs::write(&source_path, b"shared content").expect("write source");

    // First pipeline writes to the editor target cache and persists the
    // registry so the second pipeline can rehydrate the same asset id.
    let mut editor = pipeline_with_importer(&asset_dir, &project_dir, crate::CopyImporter);
    let id = editor
        .import_file(&source_path)
        .expect("editor import")
        .asset_id;
    editor.save_state().expect("save editor state");

    let android_target =
        acacia_asset::ImportTarget::standard("android", acacia_asset::ImportRole::Client).unwrap();
    let mut android = pipeline_with_importer_and_target(
        &asset_dir,
        &project_dir,
        android_target.clone(),
        crate::CopyImporter,
    );
    // Load the editor-recorded registry so the same source path resolves
    // to the same asset id under the Android target too.
    android
        .load_state()
        .expect("load registry into Android target");
    let id_android = android
        .import_file(&source_path)
        .expect("Android import")
        .asset_id;
    android.save_state().expect("save Android state");

    assert_eq!(id, id_android, "asset id should match across targets");
    let editor_cache = resolved_output_path(&editor, id);
    let android_cache = resolved_output_path(&android, id);
    assert!(
        editor_cache.exists(),
        "editor cache must exist at {}",
        editor_cache.display()
    );
    assert!(
        android_cache.exists(),
        "Android cache must exist at {}",
        android_cache.display()
    );
    assert_eq!(
        editor_cache, android_cache,
        "target manifests with identical output bytes must reference one immutable object"
    );
    let store = acacia_asset::ProjectImportStore::open(&project_dir).expect("open store");
    let editor_manifest = store.manifest(editor.target()).expect("editor manifest");
    let android_manifest = store
        .manifest(&android_target)
        .expect("Android manifest");
    assert_eq!(
        editor_manifest
            .get("assets/shared.txt")
            .expect("editor record")
            .outputs[0]
            .asset_id,
        id
    );
    assert_eq!(
        android_manifest
            .get("assets/shared.txt")
            .expect("Android record")
            .outputs[0]
            .asset_id,
        id
    );

    fs::remove_dir_all(&project_dir).ok();
}
#[test]
fn malformed_current_schema_manifest_is_rejected() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    fs::create_dir_all(&cache_dir).expect("cache dir");

    let source_path = asset_dir.join("source.txt");
    fs::write(&source_path, b"source content").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);
    pipeline.load_state().expect("load fresh state");
    pipeline.save_state().expect("commit target manifest");
    let store = acacia_asset::ProjectImportStore::open(&cache_dir).expect("open store");
    let generation = store.generation_sha256().expect("generation");
    let manifest_path = store
        .root()
        .join("generations")
        .join(generation.as_str())
        .join("manifests")
        .join(format!("{}.toml", pipeline.target().cache_key()));
    fs::write(manifest_path, b"schema = 5\nrecords = [").expect("corrupt manifest");
    let mut reloaded = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);
    assert!(reloaded.load_state().is_err());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn stale_assets_returns_changed_files() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let file = asset_dir.join("item.txt");
    fs::write(&file, b"initial").expect("write file");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    pipeline.import_all().expect("import");

    let stale_before = pipeline.stale_assets().expect("stale before");
    assert!(
        stale_before.is_empty(),
        "nothing should be stale after fresh import"
    );

    fs::write(&file, b"changed content").expect("modify file");

    let stale_after = pipeline.stale_assets().expect("stale after");
    assert_eq!(stale_after.len(), 1, "one file should be stale");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn importer_analysis_identity_change_reimports_with_same_binding() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    fs::create_dir_all(&asset_dir).expect("create assets");
    let source_path = asset_dir.join("asset.handover");
    fs::write(&source_path, b"unchanged source").expect("write source");

    let mut first_pipeline = pipeline_with_importer(
        &asset_dir,
        &project_dir,
        HandoverImporter {
            id: "handover",
            identity_salt: "first-identity",
            payload: b"first importer",
        },
    );
    let first = first_pipeline
        .import_file(&source_path)
        .expect("first import");
    first_pipeline.save_state().expect("save first state");

    let mut second_pipeline = pipeline_with_importer(
        &asset_dir,
        &project_dir,
        HandoverImporter {
            id: "handover",
            identity_salt: "second-identity",
            payload: b"second importer",
        },
    );
    second_pipeline.load_state().expect("load first state");
    let second = second_pipeline
        .import_file(&source_path)
        .expect("handover import");

    assert_eq!(second.asset_id, first.asset_id);
    assert!(!second.is_skipped());
    assert_eq!(second.importer_id, "handover");
    let output_path = second_pipeline
        .output_path(second.asset_id)
        .expect("resolve handover output")
        .expect("handover output path");
    assert_eq!(
        fs::read(output_path).expect("read handover output"),
        b"second importer"
    );
    assert_eq!(
        second_pipeline
            .manifest()
            .get("assets/asset.handover")
            .expect("handover record")
            .importer_id,
        "handover"
    );

    fs::remove_dir_all(&project_dir).ok();
}

#[test]
fn dependency_output_changes_propagate_transitively_and_unchanged_output_stops() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let root_source = asset_dir.join("a-root.chain");
    let middle_source = asset_dir.join("b-middle.chain");
    let leaf_source = asset_dir.join("c-leaf.chain");
    fs::write(&root_source, b"root").expect("write root");
    fs::write(&middle_source, b"middle").expect("write middle");
    fs::write(&leaf_source, b"v1").expect("write leaf");

    let (importer, executions) = DependencyChainImporter::new();
    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, importer);
    pipeline.import_all().expect("initial chain import");

    let leaf_id = pipeline
        .registry()
        .lookup_by_path("assets/c-leaf.chain")
        .expect("leaf registry entry")
        .id();
    let leaf_digest = pipeline
        .manifest()
        .output(leaf_id)
        .expect("leaf manifest output")
        .object_sha256
        .clone();
    let middle_snapshot = pipeline
        .manifest()
        .get("assets/b-middle.chain")
        .expect("middle import record")
        .dependency_snapshots
        .first()
        .expect("middle dependency snapshot");
    assert_eq!(middle_snapshot.asset_id, leaf_id);
    assert_eq!(middle_snapshot.object_sha256.as_ref(), Some(&leaf_digest));

    let root_before = execution_count(&executions, "a-root.chain");
    let middle_before = execution_count(&executions, "b-middle.chain");
    let leaf_before = execution_count(&executions, "c-leaf.chain");

    fs::write(&leaf_source, b"v2").expect("change leaf output");
    pipeline.import_all().expect("propagate changed leaf");
    assert_eq!(
        execution_count(&executions, "c-leaf.chain"),
        leaf_before + 1
    );
    assert_eq!(
        execution_count(&executions, "b-middle.chain"),
        middle_before + 1,
        "direct dependent must execute"
    );
    assert_eq!(
        execution_count(&executions, "a-root.chain"),
        root_before + 1,
        "transitive dependent must execute"
    );

    fs::write(&leaf_source, b"same:v1").expect("change leaf to stable output");
    pipeline
        .import_all()
        .expect("propagate stable-output baseline");
    let root_stable = execution_count(&executions, "a-root.chain");
    let middle_stable = execution_count(&executions, "b-middle.chain");
    let leaf_stable = execution_count(&executions, "c-leaf.chain");

    fs::write(&leaf_source, b"same:v2").expect("change source without changing output");
    let outcomes = pipeline
        .import_all()
        .expect("import unchanged dependency output");
    assert_eq!(
        execution_count(&executions, "c-leaf.chain"),
        leaf_stable + 1
    );
    assert_eq!(
        execution_count(&executions, "b-middle.chain"),
        middle_stable
    );
    assert_eq!(execution_count(&executions, "a-root.chain"), root_stable);
    assert!(outcomes.iter().any(|outcome| {
        outcome.source_path == "c-leaf.chain"
            && outcome.executed
            && outcome
                .artifacts
                .iter()
                .all(|artifact| artifact.kind == ArtifactChangeKind::Unchanged)
    }));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn aggregate_dependency_propagation_runs_upstream_before_downstream() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    fs::write(asset_dir.join("a-downstream.order"), b"downstream").expect("downstream source");
    fs::write(asset_dir.join("b-middle.order"), b"middle").expect("middle source");
    fs::write(asset_dir.join("z-upstream.order"), b"upstream-v1").expect("upstream source");

    let mut pipeline =
        pipeline_with_importer(&asset_dir, &cache_dir, AggregateOrderImporter::new());
    let outcomes = pipeline.import_all().expect("import aggregate chain");

    let propagated_sources: Vec<&str> = outcomes[3..]
        .iter()
        .map(|outcome| outcome.source_path.as_str())
        .collect();
    assert_eq!(
        propagated_sources,
        vec!["b-middle.order", "a-downstream.order"]
    );
    let downstream_id = pipeline
        .registry()
        .lookup_by_path("assets/a-downstream.order")
        .expect("downstream registry entry")
        .id();
    let downstream_output = pipeline
        .output_path(downstream_id)
        .expect("resolve downstream output")
        .expect("downstream output path");
    assert_eq!(
        fs::read(downstream_output).expect("read downstream output"),
        b"downstream:middle:upstream-v1"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn dependency_cycle_terminates_deterministically_without_duplicate_reimports() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let first_source = asset_dir.join("a-first.cycle");
    let last_source = asset_dir.join("z-last.cycle");
    fs::write(&first_source, b"first-v1").expect("write first cycle source");
    fs::write(&last_source, b"last-v1").expect("write last cycle source");

    let (importer, executions) = DependencyCycleImporter::new();
    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, importer);
    let outcomes = pipeline.import_all().expect("propagate through cycle");
    let imported_sources: Vec<&str> = outcomes[..2]
        .iter()
        .map(|outcome| outcome.source_path.as_str())
        .collect();
    let reimported_sources: Vec<&str> = outcomes[2..]
        .iter()
        .map(|outcome| outcome.source_path.as_str())
        .collect();
    assert_eq!(imported_sources, vec!["a-first.cycle", "z-last.cycle"]);
    assert_eq!(reimported_sources, vec!["z-last.cycle", "a-first.cycle"]);
    assert!(outcomes.iter().all(|outcome| outcome.executed));
    assert_eq!(execution_count(&executions, "a-first.cycle"), 2);
    assert_eq!(execution_count(&executions, "z-last.cycle"), 2);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

fn execution_count(executions: &ExecutionCounts, source: &str) -> usize {
    executions
        .lock()
        .expect("execution counter lock")
        .get(source)
        .copied()
        .unwrap_or_default()
}
