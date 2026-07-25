#[test]
fn centralized_evaluation_returns_status_with_the_exact_action() {
    let asset_dir = make_temp_dir().canonicalize().expect("canonical asset root");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("evaluation.txt");
    fs::write(&source, b"current source").expect("write source");

    let mut registry = crate::ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(
            crate::CopyImporter,
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .expect("register copy importer");
    let mut pipeline = registry.into_pipeline(project_root);
    let outcome = pipeline.import_file(&source).expect("import source");
    let registry_path = pipeline
        .registry_asset_path(&source)
        .expect("registry path");
    let binding = pipeline
        .registry
        .lookup_by_path(&registry_path)
        .and_then(|entry| entry.importer())
        .expect("importer binding")
        .clone();
    let request = pipeline
        .analyze_request(
            outcome.asset_id,
            &registry_path,
            &source,
            binding.settings().clone(),
        )
        .expect("analyze request");
    let validation_calls = std::cell::Cell::new(0);
    let current = pipeline
        .importer_registry
        .evaluate_action(
            binding.importer_id(),
            &request,
            &pipeline.manifest,
            |record| {
                validation_calls.set(validation_calls.get() + 1);
                pipeline.recorded_outputs_are_valid(record)
            },
        )
        .expect("evaluate current action");
    assert_eq!(
        current.status(),
        crate::ImportEvaluationStatus::Current
    );
    assert_eq!(validation_calls.get(), 1);

    fs::write(&source, b"changed source").expect("change source");
    let required = pipeline
        .importer_registry
        .evaluate_action(
            binding.importer_id(),
            &request,
            &pipeline.manifest,
            |record| {
                validation_calls.set(validation_calls.get() + 1);
                pipeline.recorded_outputs_are_valid(record)
            },
        )
        .expect("evaluate changed action");
    assert_eq!(
        required.status(),
        crate::ImportEvaluationStatus::Required
    );
    assert_eq!(
        required.action().primary().content_sha256(),
        &acacia_asset::hash_file(&source).expect("hash changed source")
    );
    assert_eq!(
        validation_calls.get(),
        1,
        "action mismatch must short-circuit store validation"
    );

    fs::remove_dir_all(project_root).ok();
}
