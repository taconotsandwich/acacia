#[test]
fn selected_import_repairs_missing_and_corrupt_outputs_without_reimporting_intact_sources() {
    for corrupt in [false, true] {
        let fixture = ActivationFixture::new();
        let (lost_id, _) = fixture.import_bytes(b"recoverable");
        let intact = fixture.project_root.join("assets/intact.txt");
        std::fs::write(&intact, b"intact").unwrap();
        let intact_id = fixture.service.import_file(&intact).unwrap().asset_id;
        let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
        let lost_output = snapshot
            .output_path(&fixture.target, lost_id)
            .unwrap()
            .unwrap();
        if corrupt {
            std::fs::write(&lost_output, b"corrupt").unwrap();
        } else {
            std::fs::remove_file(&lost_output).unwrap();
        }
        std::fs::write(&intact, b"unselected edit").unwrap();
        let selected = fixture.project_root.join("assets/selected.txt");
        std::fs::write(&selected, b"selected").unwrap();

        let outcome = fixture
            .service
            .import_file(&selected)
            .expect("repair lost outputs with selected import");
        assert_eq!(outcome.source_path, "selected.txt");
        let repaired = ProjectImportStore::open(&fixture.project_root).unwrap();
        assert_eq!(
            std::fs::read(
                repaired
                    .output_path(&fixture.target, lost_id)
                    .unwrap()
                    .unwrap()
            )
            .unwrap(),
            b"recoverable"
        );
        assert_eq!(
            std::fs::read(
                repaired
                    .output_path(&fixture.target, intact_id)
                    .unwrap()
                    .unwrap()
            )
            .unwrap(),
            b"intact"
        );
        assert_eq!(
            std::fs::read(
                repaired
                    .output_path(&fixture.target, outcome.asset_id)
                    .unwrap()
                    .unwrap()
            )
            .unwrap(),
            b"selected"
        );
    }
}

#[test]
fn selected_import_recovery_failure_preserves_the_previous_generation() {
    let fixture = ActivationFixture::new();
    let (lost_id, baseline) = fixture.import_bytes(b"recoverable");
    let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
    std::fs::remove_file(
        snapshot
            .output_path(&fixture.target, lost_id)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    std::fs::remove_file(&fixture.source).unwrap();
    let selected = fixture.project_root.join("assets/selected.txt");
    std::fs::write(&selected, b"selected").unwrap();

    fixture
        .service
        .import_file(&selected)
        .expect_err("missing source cannot be recovered");

    let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
    assert_eq!(snapshot.generation_sha256(), Some(&baseline));
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/selected.txt")
        .is_none());
}

#[test]
fn selected_import_recovery_cancellation_does_not_publish() {
    let fixture = ActivationFixture::new();
    let (lost_id, baseline) = fixture.import_bytes(b"recoverable");
    let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
    std::fs::remove_file(
        snapshot
            .output_path(&fixture.target, lost_id)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    let selected = fixture.project_root.join("assets/selected.txt");
    std::fs::write(&selected, b"selected").unwrap();
    let cancellation = ImportBatchCancellation::new();
    let mut planned = Vec::new();
    let mut progress = |event| match event {
        ImportBatchProgress::Planned { actions } => planned = actions,
        ImportBatchProgress::ActionCompleted { .. } => cancellation.cancel(),
        _ => {}
    };
    let mut reporter =
        crate::pipeline::ImportBatchProgressReporter::new(&cancellation, &mut progress);
    let mut transaction = fixture.service.begin().unwrap();
    let result = transaction
        .import_files_with_progress(&[selected], ImportOptions::default(), &mut reporter)
        .unwrap();
    assert!(matches!(result, crate::pipeline::ImportBatchRun::Cancelled));
    drop(transaction);
    assert_eq!(
        planned
            .iter()
            .map(|action| action.source_path.as_str())
            .collect::<Vec<_>>(),
        ["assets/activation.txt", "assets/selected.txt"]
    );
    let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
    assert_eq!(snapshot.generation_sha256(), Some(&baseline));
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/selected.txt")
        .is_none());
}

#[test]
fn selected_import_leaves_other_targets_unmaterialized() {
    let fixture = ActivationFixture::new();
    let target = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target.clone(),
        vec!["acacia-core".to_owned()],
        Vec::new(),
    )
    .unwrap();
    let other = ProjectImportService::fixture(
        &fixture.project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .unwrap();
    let source = fixture.project_root.join("assets/other.txt");
    std::fs::write(&source, b"other target").unwrap();
    let other_id = other.import_file(&source).unwrap().asset_id;
    let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
    let other_manifest = snapshot.manifest(&target).unwrap().clone();
    let other_output = snapshot.output_path(&target, other_id).unwrap().unwrap();
    std::fs::remove_file(&other_output).unwrap();

    fixture.import_bytes(b"editor target");

    let snapshot = ProjectImportStore::open(&fixture.project_root).unwrap();
    assert_eq!(
        snapshot.manifest(&target).unwrap().to_toml().unwrap(),
        other_manifest.to_toml().unwrap()
    );
    assert!(!other_output.exists());
}
