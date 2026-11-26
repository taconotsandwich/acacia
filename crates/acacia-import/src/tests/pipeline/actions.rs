#[test]
fn import_record_contains_the_exact_materialized_action() {
    let asset_dir = make_temp_dir()
        .canonicalize()
        .expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("identity.txt");
    fs::write(&source, b"identity source").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, CopyImporter::default());
    let outcome = pipeline.import_file(&source).expect("import source");

    let source_key = acacia_asset::AssetKey::project("identity.txt").unwrap();
    let record = pipeline
        .manifest()
        .get(&source_key)
        .expect("materialized import record");
    assert_eq!(record.action.primary().asset_id(), outcome.asset_id);
    assert_eq!(
        record.action.primary().content_sha256(),
        &acacia_asset::hash_file(&source).expect("hash source")
    );
    assert_eq!(record.action.primary().source_key(), &source_key);
    assert_eq!(record.action.importer().importer_id(), "copy");
    assert_eq!(
        record.action.importer().implementation(),
        &acacia_asset::ImporterImplementation::BuiltIn
    );
    assert_eq!(
        record.action.importer().engine_identity(),
        "acacia-test-engine"
    );

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn unchanged_import_skips_only_when_the_complete_action_matches() {
    let asset_dir = make_temp_dir()
        .canonicalize()
        .expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("stable.txt");
    fs::write(&source, b"stable source").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, CopyImporter::default());

    assert!(
        pipeline
            .import_file(&source)
            .expect("first import")
            .executed
    );
    assert!(pipeline
        .import_file(&source)
        .expect("unchanged import")
        .is_skipped());
    fs::write(&source, b"changed source").expect("change source");
    assert!(
        pipeline
            .import_file(&source)
            .expect("changed import")
            .executed
    );

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn skip_revalidation_executes_when_an_input_changes_before_return() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("race.skiprace");
    let sidecar = asset_dir.join("race.skiprace.input");
    fs::write(&source, b"source").expect("write source");
    fs::write(&sidecar, b"initial").expect("write sidecar");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, SkipRaceImporter);
    assert!(
        pipeline
            .import_file(&source)
            .expect("first import")
            .executed
    );
    fs::write(
        asset_dir.join("race.skiprace.trigger"),
        b"mutate during skip revalidation",
    )
    .expect("arm skip revalidation race");
    assert!(
        pipeline.import_file(&source).expect("race import").executed,
        "changed input must prevent the skip return"
    );
    assert_eq!(fs::read(sidecar).unwrap(), b"changed before skip");

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn import_rejects_declarations_that_change_after_planning() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("race.skiprace");
    let sidecar = asset_dir.join("race.skiprace.input");
    let trigger = asset_dir.join("race.skiprace.declarations-trigger");
    fs::write(&source, b"source").expect("write source");
    fs::write(&sidecar, b"input").expect("write sidecar");
    fs::write(&trigger, b"trigger").expect("write trigger");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, SkipRaceImporter);
    let error = pipeline
        .import_file(&source)
        .expect_err("changed declarations must invalidate the plan");

    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::InputsChanged
    );
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn action_records_present_and_missing_claimed_source_inputs() {
    let asset_dir = make_temp_dir()
        .canonicalize()
        .expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("hero.sidecared");
    let sidecar = asset_dir.join("hero.sidecared.sidecar");
    fs::write(&source, b"source").expect("write source");
    fs::write(&sidecar, b"sidecar").expect("write sidecar");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, SidecarAwareImporter);
    pipeline.import_file(&source).expect("import with sidecar");

    let source_key = acacia_asset::AssetKey::project("hero.sidecared").unwrap();
    let sidecar_key = acacia_asset::AssetKey::project("hero.sidecared.sidecar").unwrap();
    let present = &pipeline
        .manifest()
        .get(&source_key)
        .expect("record with sidecar")
        .action
        .source_inputs()[0];
    assert_eq!(present.source_key(), &sidecar_key);
    assert_eq!(
        present.content_sha256(),
        Some(&acacia_asset::hash_file(&sidecar).expect("hash sidecar"))
    );
    assert!(present.is_claimed());

    fs::remove_file(&sidecar).expect("remove optional sidecar");
    pipeline
        .import_file(&source)
        .expect("import with missing sidecar");
    let missing = &pipeline
        .manifest()
        .get(&source_key)
        .expect("record without sidecar")
        .action
        .source_inputs()[0];
    assert_eq!(missing.source_key(), &sidecar_key);
    assert_eq!(missing.content_sha256(), None);
    assert!(missing.is_claimed());

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn import_aborts_when_a_declared_input_changes_during_execute() {
    let asset_dir = make_temp_dir()
        .canonicalize()
        .expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("changing.race");
    let input = asset_dir.join("changing.race.input");
    fs::write(&source, b"source").expect("write source");
    fs::write(&input, b"before execute").expect("write declared input");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, MutatingInputImporter);
    let error = pipeline
        .import_file(&source)
        .expect_err("input mutation must abort publication");
    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Evaluation
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::InputsChanged
    );
    assert!(error.message().contains("inputs changed"));

    let source_key = acacia_asset::AssetKey::project("changing.race").unwrap();
    assert!(pipeline.manifest().get(&source_key).is_none());
    assert!(pipeline
        .registry()
        .lookup_by_path("assets/changing.race")
        .is_none());

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn analyze_request_rejects_primary_path_outside_asset_root() {
    let asset_dir = make_temp_dir()
        .canonicalize()
        .expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let outside_source = project_root.join("outside.probe");
    fs::write(&outside_source, b"outside").expect("write outside source");
    let asset_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("outside.probe").unwrap();
    let error = acacia_asset::ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        outside_source.to_string_lossy(),
        asset_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        std::collections::BTreeMap::from([(source_key, asset_id)]),
    )
    .expect_err("outside-root primary path must be rejected");
    assert!(matches!(
        error,
        acacia_asset::ImportAnalyzeRequestError::InvalidSourcePath { .. }
    ));

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn action_rejects_a_manifest_for_a_different_target() {
    let asset_dir = make_temp_dir()
        .canonicalize()
        .expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("target.txt");
    fs::write(&source, b"target").expect("write source");
    let asset_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("target.txt").unwrap();
    let request = acacia_asset::ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        std::collections::BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let other_target =
        acacia_asset::ImportTarget::standard("android", acacia_asset::ImportRole::Server).unwrap();
    let manifest = acacia_asset::ImportManifest::new(other_target);
    let registry = fixture_worker_registry(acacia_asset::ImportTarget::default(), ["acacia-core"]);

    let error = registry
        .materialize_action("copy", &request, &manifest)
        .expect_err("mismatched manifest target must be rejected");
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidAction
    );
    assert!(error.to_string().contains("does not match manifest target"));

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn pipeline_canonicalizes_a_relative_project_root_before_import() {
    let current_dir = std::env::current_dir()
        .expect("current directory")
        .canonicalize()
        .expect("canonical current directory");
    let project = tempfile::Builder::new()
        .prefix("acacia-relative-project-")
        .tempdir_in(&current_dir)
        .expect("create relative project");
    let project_root = project.path();
    let asset_dir = project_root.join("assets");
    fs::create_dir_all(&asset_dir).expect("create relative project");
    let source = asset_dir.join("relative.txt");
    fs::write(&source, b"relative root").expect("write source");
    let relative_root = project_root
        .strip_prefix(&current_dir)
        .expect("relative project path");

    let registry = fixture_worker_registry(acacia_asset::ImportTarget::default(), ["acacia-core"]);
    let mut pipeline = ImportPipeline::with_importer_registry(relative_root, registry, None);
    assert!(
        pipeline
            .import_file(&source)
            .expect("relative import")
            .executed
    );
    assert!(pipeline.asset_dir.is_absolute());
}

#[cfg(unix)]
#[test]
fn discovery_rejects_symlinked_asset_inputs() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root");
    let outside = project_root.join("outside.txt");
    fs::write(&outside, b"outside").expect("write outside source");
    std::os::unix::fs::symlink(&outside, asset_dir.join("linked.txt"))
        .expect("create asset symlink");

    let mut pipeline = pipeline_with_importer(&asset_dir, project_root, CopyImporter::default());
    let error = pipeline
        .import_all()
        .expect_err("asset discovery must reject symlinks");
    assert!(error.to_string().contains("rejects noncanonical symlink"));
    assert!(pipeline.registry().all_entries().is_empty());

    fs::remove_dir_all(project_root).ok();
}

#[cfg(unix)]
#[test]
fn pipeline_rejects_a_symlinked_project_asset_root() {
    let project = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), project.path().join("assets"))
        .expect("create symlinked asset root");

    let registry = fixture_worker_registry(acacia_asset::ImportTarget::default(), ["acacia-core"]);
    let mut pipeline = ImportPipeline::with_importer_registry(project.path(), registry, None);
    let error = pipeline
        .import_all()
        .expect_err("project asset root symlink must be rejected");
    assert!(error
        .to_string()
        .contains("must be a non-symlink directory"));
}

#[test]
fn exact_targets_can_share_an_identical_artifact_object() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    fs::create_dir_all(&asset_dir).expect("create asset directory");
    let source = asset_dir.join("shared.txt");
    fs::write(&source, b"shared content").expect("write source");

    let mut editor = pipeline_with_importer(&asset_dir, &project_dir, CopyImporter::default());
    let asset_id = editor.import_file(&source).expect("editor import").asset_id;
    editor.save_state().expect("save editor state");

    let android_target =
        acacia_asset::ImportTarget::standard("android", acacia_asset::ImportRole::Client).unwrap();
    let mut android = pipeline_with_importer_and_target(
        &asset_dir,
        &project_dir,
        android_target.clone(),
        CopyImporter::default(),
    );
    android.load_state().expect("load registry");
    let android_id = android
        .import_file(&source)
        .expect("android import")
        .asset_id;
    android.save_state().expect("save android state");

    assert_eq!(asset_id, android_id);
    assert_ne!(
        editor
            .manifest()
            .get(&acacia_asset::AssetKey::project("shared.txt").unwrap())
            .unwrap()
            .action
            .target(),
        android
            .manifest()
            .get(&acacia_asset::AssetKey::project("shared.txt").unwrap())
            .unwrap()
            .action
            .target()
    );
    assert_eq!(
        resolved_output_path(&editor, asset_id),
        resolved_output_path(&android, asset_id)
    );

    fs::remove_dir_all(project_dir).ok();
}

#[test]
fn changing_the_analyzed_action_variant_reimports() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    fs::create_dir_all(&asset_dir).expect("create assets");
    let source = asset_dir.join("asset.handover");
    fs::write(&source, b"unchanged source").expect("write source");

    let mut first_pipeline =
        pipeline_with_importer(&asset_dir, &project_dir, HandoverFirstImporter);
    let first = first_pipeline.import_file(&source).expect("first import");
    first_pipeline.save_state().expect("save first state");

    let mut second_pipeline =
        pipeline_with_importer(&asset_dir, &project_dir, HandoverSecondImporter);
    second_pipeline.load_state().expect("load first state");
    let second = second_pipeline.import_file(&source).expect("second import");

    assert_eq!(second.asset_id, first.asset_id);
    assert!(second.executed);
    let source_key = acacia_asset::AssetKey::project("asset.handover").unwrap();
    assert_eq!(
        second_pipeline
            .manifest()
            .get(&source_key)
            .unwrap()
            .action
            .importer()
            .action_variant(),
        "second-identity"
    );
    assert_eq!(
        fs::read(resolved_output_path(&second_pipeline, second.asset_id))
            .expect("read second output"),
        b"second importer"
    );

    fs::remove_dir_all(project_dir).ok();
}

#[test]
fn action_records_current_dependency_object_digest_and_propagates_changes() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let root_source = asset_dir.join("a-root.chain");
    let middle_source = asset_dir.join("b-middle.chain");
    let leaf_source = asset_dir.join("c-leaf.chain");
    fs::write(&root_source, b"root").expect("write root");
    fs::write(&middle_source, b"middle").expect("write middle");
    fs::write(&leaf_source, b"v1").expect("write leaf");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, DependencyChainImporter);
    let initial = pipeline.import_all().expect("initial chain import");
    assert_eq!(
        initial
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["c-leaf.chain", "b-middle.chain", "a-root.chain"]
    );
    assert!(initial.iter().all(|outcome| outcome.executed));

    let root_id = pipeline
        .registry()
        .lookup_by_path("assets/a-root.chain")
        .unwrap()
        .id();
    assert_eq!(
        fs::read(resolved_output_path(&pipeline, root_id)).unwrap(),
        b"root:middle:v1"
    );

    let leaf_id = pipeline
        .registry()
        .lookup_by_path("assets/c-leaf.chain")
        .unwrap()
        .id();
    let leaf_digest = pipeline
        .manifest()
        .output(leaf_id)
        .unwrap()
        .object_sha256
        .clone();
    let middle_key = acacia_asset::AssetKey::project("b-middle.chain").unwrap();
    let dependency = &pipeline
        .manifest()
        .get(&middle_key)
        .unwrap()
        .action
        .asset_dependencies()[0];
    assert_eq!(dependency.asset_id(), leaf_id);
    assert_eq!(dependency.object_sha256(), Some(&leaf_digest));
    assert_eq!(dependency.references(), ["project://assets/c-leaf.chain"]);

    fs::write(&leaf_source, b"v2").expect("change leaf");
    let changed = pipeline.import_all().expect("propagate changed leaf");
    assert_eq!(
        changed
            .iter()
            .filter(|outcome| outcome.executed)
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["c-leaf.chain", "b-middle.chain", "a-root.chain"]
    );
    assert!(action_executed(&changed, "c-leaf.chain"));
    assert!(action_executed(&changed, "b-middle.chain"));
    assert!(action_executed(&changed, "a-root.chain"));
    assert_eq!(
        fs::read(resolved_output_path(&pipeline, root_id)).unwrap(),
        b"root:middle:v2"
    );

    fs::write(&leaf_source, b"same:v1").expect("set stable dependency output");
    pipeline
        .import_all()
        .expect("establish stable dependency output");

    fs::write(&leaf_source, b"same:v2").expect("change source without changing output");
    let outcomes = pipeline
        .import_all()
        .expect("import unchanged dependency output");
    assert!(action_executed(&outcomes, "c-leaf.chain"));
    assert!(!action_executed(&outcomes, "b-middle.chain"));
    assert!(!action_executed(&outcomes, "a-root.chain"));
    assert!(outcomes.iter().any(|outcome| {
        outcome.source_path == "c-leaf.chain"
            && outcome.executed
            && outcome
                .artifacts
                .iter()
                .all(|artifact| artifact.kind == ArtifactChangeKind::Unchanged)
    }));

    fs::remove_dir_all(asset_dir).ok();
    fs::remove_dir_all(cache_dir).ok();
}

#[test]
fn aggregate_dependency_propagation_runs_upstream_before_downstream() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    fs::write(asset_dir.join("a-downstream.order"), b"downstream").unwrap();
    fs::write(asset_dir.join("b-middle.order"), b"middle").unwrap();
    fs::write(asset_dir.join("z-upstream.order"), b"upstream-v1").unwrap();

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, AggregateOrderImporter);
    let outcomes = pipeline.import_all().expect("import aggregate chain");
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        [
            "z-upstream.order",
            "b-middle.order",
            "a-downstream.order"
        ]
    );
    assert!(outcomes.iter().all(|outcome| outcome.executed));
    let downstream_id = pipeline
        .registry()
        .lookup_by_path("assets/a-downstream.order")
        .expect("downstream registry entry")
        .id();
    assert_eq!(
        fs::read(resolved_output_path(&pipeline, downstream_id)).expect("read downstream output"),
        b"downstream:middle:upstream-v1"
    );

    fs::remove_dir_all(asset_dir).ok();
    fs::remove_dir_all(cache_dir).ok();
}

#[test]
fn dependency_cycle_is_rejected_before_publication() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    fs::write(asset_dir.join("a-first.cycle"), b"first-v1").unwrap();
    fs::write(asset_dir.join("z-last.cycle"), b"last-v1").unwrap();

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, DependencyCycleImporter);
    let error = pipeline
        .import_all()
        .expect_err("cyclic import dependencies must not execute");
    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Evaluation
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidAction
    );
    assert!(matches!(
        error.context(),
        acacia_import_protocol::ImportFailureContext::Project { .. }
    ));
    assert!(error.message().contains("a-first.cycle"));
    assert!(error.message().contains("z-last.cycle"));
    assert!(pipeline
        .manifest()
        .get(&acacia_asset::AssetKey::project("a-first.cycle").unwrap())
        .is_none());
    assert!(pipeline
        .manifest()
        .get(&acacia_asset::AssetKey::project("z-last.cycle").unwrap())
        .is_none());
    assert!(pipeline
        .registry()
        .lookup_by_path("assets/a-first.cycle")
        .is_none());
    assert!(pipeline
        .registry()
        .lookup_by_path("assets/z-last.cycle")
        .is_none());

    fs::remove_dir_all(asset_dir).ok();
    fs::remove_dir_all(cache_dir).ok();
}
