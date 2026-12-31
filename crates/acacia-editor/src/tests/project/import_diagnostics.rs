struct BackgroundImportDiagnosticsFixture {
    _temp: tempfile::TempDir,
    state: EditorState,
    service: acacia_import::ProjectImportService,
    generation: acacia_asset::Sha256Digest,
    outcome: acacia_import::ImportOutcome,
    primary_id: AssetId,
    subasset_id: AssetId,
    unrelated_id: AssetId,
}

fn background_import_diagnostics_fixture() -> BackgroundImportDiagnosticsFixture {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let source_path = project_dir.join("assets/custom/multi.txt");
    let unrelated_path = project_dir.join("assets/custom/unrelated.txt");
    std::fs::create_dir_all(source_path.parent().unwrap()).unwrap();
    std::fs::write(&source_path, "primary").unwrap();
    std::fs::write(&unrelated_path, "unrelated").unwrap();

    let catalog = test_importer_catalog("copy", "txt");
    let mut registry = AssetRegistry::new();
    let primary_id = catalog
        .register_imported_source(&mut registry, "assets/custom/multi.txt", "acacia.loader.text")
        .unwrap();
    let subasset_id = registry
        .register_generated_subasset(primary_id, "child", "SubAsset")
        .unwrap();
    let unrelated_id = catalog
        .register_imported_source(&mut registry, "assets/custom/unrelated.txt", "acacia.loader.text")
        .unwrap();
    write_test_registry(&project_dir, &registry);

    let target = ImportTarget::default();
    let store = publish_test_import_record(
        &project_dir,
        &target,
        ImportRecord {
            action: test_import_action(
                primary_id,
                "assets/custom/multi.txt",
                acacia_asset::hash_bytes(b"primary-action"),
                target.clone(),
                Vec::new(),
            ),
            outputs: vec![
                ManifestOutput {
                    asset_id: primary_id,
                    subasset: None,
                    type_name: "acacia.loader.text".to_string(),
                    object_sha256: acacia_asset::hash_bytes(b"unprepared-primary"),
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
                ManifestOutput {
                    asset_id: subasset_id,
                    subasset: Some("child".to_string()),
                    type_name: "SubAsset".to_string(),
                    object_sha256: acacia_asset::hash_bytes(b"unprepared-child"),
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
            ],
        },
        &[("primary.bin", b"primary"), ("child.bin", b"child")],
    );
    let generation = store
        .generation_sha256()
        .cloned()
        .expect("fixture publishes an exact generation");
    refresh_project_assets(&service, &mut state).unwrap();

    let outcome = acacia_import::ImportOutcome {
        asset_id: primary_id,
        importer_id: "copy".to_string(),
        source_path: "assets/custom/multi.txt".to_string(),
        executed: true,
        artifacts: vec![acacia_import::ArtifactChange {
            kind: acacia_import::ArtifactChangeKind::Updated,
            asset_id: subasset_id,
            subasset: Some("child".to_string()),
            type_name: "SubAsset".to_string(),
            output_path: project_dir.join("opaque-child-output"),
            object_sha256: acacia_asset::hash_bytes(b"child"),
            dependencies: Vec::new(),
        }],
    };

    BackgroundImportDiagnosticsFixture {
        _temp: temp,
        state,
        service,
        generation,
        outcome,
        primary_id,
        subasset_id,
        unrelated_id,
    }
}

fn seed_import_diagnostics(state: &mut EditorState, target: &ImportTarget, asset_ids: &[AssetId]) {
    let assets = state.snapshot().assets;
    for asset_id in asset_ids {
        let asset = assets
            .iter()
            .find(|asset| asset.id == asset_id.to_string())
            .expect("fixture asset")
            .clone();
        let failure = acacia_import::ImportFailure::new(
            acacia_import::ImportFailurePhase::Execution,
            acacia_import::ImportFailureKind::ImporterRejected,
            target.clone(),
            acacia_import::ImportFailureContext::Source {
                source_path: asset.path.clone(),
                source_key: None,
                asset_id: Some(*asset_id),
                importer_id: Some("copy".to_string()),
            },
            format!("fixture import failed for {}", asset.path),
        )
        .unwrap();
        state.set_asset_import_diagnostic(&asset, &failure);
    }
}

fn import_diagnostic_ids(state: &EditorState) -> std::collections::BTreeSet<String> {
    state
        .snapshot()
        .diagnostics
        .into_iter()
        .filter_map(|diagnostic| diagnostic.asset_id().map(str::to_string))
        .collect()
}

#[test]
fn failed_background_import_apply_preserves_import_diagnostics() {
    let mut fixture = background_import_diagnostics_fixture();
    let expected = [
        fixture.primary_id,
        fixture.subasset_id,
        fixture.unrelated_id,
    ];
    seed_import_diagnostics(&mut fixture.state, &ImportTarget::default(), &expected);
    let missing_generation = acacia_asset::hash_bytes(b"missing import generation");
    assert_ne!(missing_generation, fixture.generation);

    let result = apply_background_import_outcome(
        &fixture.service,
        &mut fixture.state,
        std::slice::from_ref(&fixture.outcome),
        &missing_generation,
        None,
    );

    assert!(result.is_err());
    assert_eq!(
        import_diagnostic_ids(&fixture.state),
        expected.into_iter().map(|id| id.to_string()).collect()
    );
}

#[test]
fn successful_exact_generation_apply_clears_matching_primary_and_artifact_diagnostics() {
    let mut fixture = background_import_diagnostics_fixture();
    let seeded = [
        fixture.primary_id,
        fixture.subasset_id,
        fixture.unrelated_id,
    ];
    seed_import_diagnostics(&mut fixture.state, &ImportTarget::default(), &seeded);

    apply_background_import_outcome(
        &fixture.service,
        &mut fixture.state,
        std::slice::from_ref(&fixture.outcome),
        &fixture.generation,
        None,
    )
    .unwrap();

    assert_eq!(
        import_diagnostic_ids(&fixture.state),
        std::collections::BTreeSet::from([fixture.unrelated_id.to_string()])
    );
    let asset_ids = fixture
        .state
        .snapshot()
        .assets
        .iter()
        .map(|asset| asset.id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(asset_ids.contains(&fixture.primary_id.to_string()));
    assert!(asset_ids.contains(&fixture.subasset_id.to_string()));
    assert!(asset_ids.contains(&fixture.unrelated_id.to_string()));
}

/// Creating an asset imports it, which is new work: a failure the Console
/// showed once before reports again the next time it happens.
#[test]
fn creating_an_asset_lets_a_failure_reported_once_report_again() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, temp.path().join("project"), None).unwrap();
    let message = "The descriptor manifest can't be read.";
    let report = |state: &mut EditorState| state.report_error_once("descriptor-manifest-broken", message, "scripting");
    report(&mut state);
    report(&mut state);

    create_material_asset(&service, &mut state, "Red", [1.0, 0.0, 0.0, 1.0]).unwrap();
    report(&mut state);

    let snapshot = state.snapshot();
    let reported = snapshot.console_entries.iter().filter(|entry| entry.message == message);
    assert_eq!(reported.count(), 2);
}

/// A created shader that does not compile shows its failure on its asset, as
/// it would once imported any other way.
#[test]
fn creating_a_shader_that_does_not_compile_shows_its_failure() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().canonicalize().unwrap();
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(
        project_dir.join("shaders.acaprj"),
        "[project]\n\n[engine]\nversion = \"acacia-test-engine\"\n\n\
         [engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .unwrap();
    let mut state = EditorState::default();
    let (_, service) = open_project_into_state(&mut state, &project_dir, None).unwrap();
    assert!(import_diagnostic_ids(&state).is_empty());

    let broken = "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return unknown_var; }\n";
    let (_, shader) =
        create_project_asset(&service, &mut state, "assets/shaders/common.wgsl", broken.as_bytes()).unwrap();

    assert_eq!(
        import_diagnostic_ids(&state),
        std::collections::BTreeSet::from([shader.to_string()])
    );
}
