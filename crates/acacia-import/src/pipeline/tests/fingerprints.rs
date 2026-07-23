#[test]
fn reimport_triggered_when_sidecar_changes() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("with.sidecared");
    fs::write(&source_path, b"primary content").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(SidecarAwareImporter)
        .expect("register sidecar-aware importer");

    pipeline.import_all().expect("first import");
    let fp_no_sidecar = pipeline
        .manifest()
        .get_for_profile("assets/with.sidecared", &default_target_cache_key())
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
        .get_for_profile("assets/with.sidecared", &default_target_cache_key())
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
        .get_for_profile("assets/with.sidecared", &default_target_cache_key())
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
fn two_targets_produce_distinct_cache_files() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("shared.txt");
    fs::write(&source_path, b"shared content").expect("write source");

    // First pipeline writes to the editor target cache and persists the
    // registry so the second pipeline can rehydrate the same asset id.
    let mut editor = ImportPipeline::new(&asset_dir, &cache_dir);
    editor
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    let id = editor
        .import_file(&source_path)
        .expect("editor import")
        .asset_id;
    editor.save_state().expect("save editor state");

    let android_target = acacia_asset::ImportTarget::standard(
        "android",
        acacia_asset::ImportRole::Client,
    )
    .unwrap();
    let mut android = ImportPipeline::with_target(&asset_dir, &cache_dir, android_target);
    android
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    // Load the editor-recorded registry so the same source path resolves
    // to the same asset id under the Android target too.
    android.load_state().expect("load registry into Android target");
    let id_android = android
        .import_file(&source_path)
        .expect("Android import")
        .asset_id;

    assert_eq!(id, id_android, "asset id should match across targets");
    let editor_cache = cache_dir
        .join(editor.target().cache_key())
        .join(format!("{}.bin", id));
    let android_cache = cache_dir
        .join(android.target().cache_key())
        .join(format!("{}.bin", id));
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
    assert_ne!(editor_cache, android_cache);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn manifest_without_required_schema_is_rejected() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    fs::create_dir_all(&cache_dir).expect("cache dir");

    let source_path = asset_dir.join("source.txt");
    fs::write(&source_path, b"source content").expect("write source");

    let placeholder_id = AssetId::new();
    let schema_less_manifest = format!(
        r#"
[[entries]]
asset_id = "{}"
source_hash = "stale"
output_hash = "stale_out"
dependencies = []
"#,
        placeholder_id
    );
    fs::write(cache_dir.join("import.manifest"), schema_less_manifest)
        .expect("write schema-less manifest");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    assert!(pipeline.load_state().is_err());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn stale_assets_returns_changed_files() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let file = asset_dir.join("item.txt");
    fs::write(&file, b"initial").expect("write file");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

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
    let cache_dir = project_dir.join("cache");
    fs::create_dir_all(&asset_dir).expect("create assets");
    let source_path = asset_dir.join("asset.handover");
    fs::write(&source_path, b"unchanged source").expect("write source");

    let mut first_pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    first_pipeline
        .register_importer(HandoverImporter {
            id: "handover",
            identity_salt: "first-identity",
            payload: b"first importer",
        })
        .expect("register first importer");
    let first = first_pipeline
        .import_file(&source_path)
        .expect("first import");
    first_pipeline.save_state().expect("save first state");

    let mut second_pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    second_pipeline
        .register_importer(HandoverImporter {
            id: "handover",
            identity_salt: "second-identity",
            payload: b"second importer",
        })
        .expect("register second importer");
    second_pipeline.load_state().expect("load first state");
    let second = second_pipeline
        .import_file(&source_path)
        .expect("handover import");

    assert_eq!(second.asset_id, first.asset_id);
    assert!(!second.is_skipped());
    assert_eq!(second.importer_id, "handover");
    let output_path = second_pipeline
        .output_path(second.asset_id)
        .expect("handover output path");
    assert_eq!(
        fs::read(output_path).expect("read handover output"),
        b"second importer"
    );
    assert_eq!(
        second_pipeline
            .manifest()
            .get_for_profile("assets/asset.handover", &default_target_cache_key())
            .expect("handover record")
            .importer_id,
        "handover"
    );

    fs::remove_dir_all(&project_dir).ok();
}

#[cfg(feature = "acacia-audio")]
#[test]
fn audio_sidecar_edit_forces_reimport() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("tone.wav");
    fs::write(&source_path, test_wav_bytes()).expect("write wav");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::AudioImporter)
        .expect("register audio importer");
    let first = pipeline.import_file(&source_path).expect("first audio import");
    let first_hash = pipeline
        .manifest()
        .output_for_profile(first.asset_id, &default_target_cache_key())
        .expect("first audio output")
        .output_hash
        .clone();

    let sidecar = crate::audio_importer::audio_sidecar_path(&source_path).expect("sidecar path");
    fs::write(&sidecar, "load_type = \"streaming\"\n").expect("write sidecar");
    let second = pipeline
        .import_file(&source_path)
        .expect("streaming audio import");
    let second_hash = pipeline
        .manifest()
        .output_for_profile(second.asset_id, &default_target_cache_key())
        .expect("streaming audio output")
        .output_hash
        .clone();
    assert!(!second.is_skipped());
    assert_ne!(second_hash, first_hash);

    fs::write(&sidecar, "load_type = \"buffer\"\n").expect("edit sidecar");
    let third = pipeline
        .import_file(&source_path)
        .expect("buffer audio import");
    let third_hash = pipeline
        .manifest()
        .output_for_profile(third.asset_id, &default_target_cache_key())
        .expect("buffer audio output")
        .output_hash
        .clone();
    assert!(!third.is_skipped());
    assert_ne!(third_hash, second_hash);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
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
    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(importer)
        .expect("register dependency importer");
    pipeline.import_all().expect("initial chain import");

    let root_before = execution_count(&executions, "a-root.chain");
    let middle_before = execution_count(&executions, "b-middle.chain");
    let leaf_before = execution_count(&executions, "c-leaf.chain");

    fs::write(&leaf_source, b"v2").expect("change leaf output");
    pipeline.import_all().expect("propagate changed leaf");
    assert_eq!(execution_count(&executions, "c-leaf.chain"), leaf_before + 1);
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
    pipeline.import_all().expect("propagate stable-output baseline");
    let root_stable = execution_count(&executions, "a-root.chain");
    let middle_stable = execution_count(&executions, "b-middle.chain");
    let leaf_stable = execution_count(&executions, "c-leaf.chain");

    fs::write(&leaf_source, b"same:v2").expect("change source without changing output");
    let outcomes = pipeline
        .import_all()
        .expect("import unchanged dependency output");
    assert_eq!(execution_count(&executions, "c-leaf.chain"), leaf_stable + 1);
    assert_eq!(execution_count(&executions, "b-middle.chain"), middle_stable);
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(AggregateOrderImporter::new())
        .expect("register aggregate-order importer");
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
    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(importer)
        .expect("register dependency-cycle importer");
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

#[cfg(feature = "acacia-audio")]
fn test_wav_bytes() -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut cursor, spec).expect("create wav writer");
        for _ in 0..128 {
            writer.write_sample(0i16).expect("write wav sample");
        }
        writer.finalize().expect("finalize wav");
    }
    cursor.into_inner()
}
