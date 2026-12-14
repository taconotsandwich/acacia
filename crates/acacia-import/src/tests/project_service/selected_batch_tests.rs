#[test]
fn claimed_selected_input_retains_claim_owner_and_ordinary_consumers() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let owner = asset_dir.join("owner.selectowner");
    let consumer = asset_dir.join("consumer.selectconsumer");
    let shared = asset_dir.join("shared.txt");
    std::fs::write(&owner, b"owner").expect("write owner");
    std::fs::write(&consumer, b"consumer").expect("write consumer");
    std::fs::write(&shared, b"shared").expect("write shared");

    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish authoritative graph");
    assert_eq!(
        service
            .dependency_index()
            .expect("read published dependency index")
            .get("assets/shared.txt"),
        Some(&vec![
            "assets/consumer.selectconsumer".to_string(),
            "assets/owner.selectowner".to_string(),
        ])
    );

    std::fs::write(&shared, b"changed shared").expect("change claimed input");
    let cancellation = ImportBatchCancellation::new();
    let mut progress = Vec::new();
    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&shared),
            ImportOptions::default(),
            &cancellation,
            |event| progress.push(event),
        )
        .expect("import claimed input owners");
    let ImportBatchCompletion::Published { outcomes, .. } = completion else {
        panic!("claimed input import must publish");
    };

    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["consumer.selectconsumer", "owner.selectowner"]
    );
    assert!(outcomes.iter().all(|outcome| outcome.executed));
    let expected_actions = vec![
        "assets/consumer.selectconsumer".to_string(),
        "assets/owner.selectowner".to_string(),
    ];
    let expected_expansion = vec![
        "assets/consumer.selectconsumer".to_string(),
        "assets/owner.selectowner".to_string(),
        "assets/shared.txt".to_string(),
    ];
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::PlanExpanded { source_paths } => Some(source_paths.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [expected_expansion]
    );
    assert_eq!(
        progress
            .iter()
            .find_map(|event| match event {
                ImportBatchProgress::Planned { actions } => Some(
                    actions
                        .iter()
                        .map(|action| action.source_path.clone())
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .expect("planned actions"),
        expected_actions
    );

    let snapshot = ProjectImportStore::open(&project_root).expect("open published graph");
    let shared_key = acacia_asset::AssetKey::project("assets/shared.txt").unwrap();
    assert!(snapshot
        .manifest(&ImportTarget::default())
        .expect("target manifest")
        .get(&shared_key)
        .is_none());
}

#[test]
fn published_claim_release_reconsiders_selected_importer_source() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let owner = asset_dir.join("owner.selectowner");
    let consumer = asset_dir.join("consumer.selectconsumer");
    let shared = asset_dir.join("shared.txt");
    std::fs::write(&owner, b"owner").expect("write owner");
    std::fs::write(&consumer, b"consumer").expect("write consumer");
    std::fs::write(&shared, b"shared").expect("write shared");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish claimed graph");
    std::fs::write(&owner, b"release").expect("release published claim");
    std::fs::write(&shared, b"changed shared").expect("change selected source");
    let cancellation = ImportBatchCancellation::new();

    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&shared),
            ImportOptions::default(),
            &cancellation,
            |_| {},
        )
        .expect("reconsider selected direct importer");
    let ImportBatchCompletion::Published { outcomes, .. } = completion else {
        panic!("released claim batch must publish");
    };

    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        [
            "consumer.selectconsumer",
            "owner.selectowner",
            "shared.txt"
        ]
    );
    let snapshot = ProjectImportStore::open(&project_root).expect("open released graph");
    let shared_key = acacia_asset::AssetKey::project("assets/shared.txt").unwrap();
    assert!(snapshot
        .manifest(&ImportTarget::default())
        .expect("target manifest")
        .get(&shared_key)
        .is_some());
}

#[test]
fn new_selected_dependency_resolves_through_published_claim_owner() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let owner = asset_dir.join("owner.selectowner");
    let shared = asset_dir.join("shared.auxiliary");
    std::fs::write(&owner, b"claim auxiliary").expect("write owner");
    std::fs::write(&shared, b"shared").expect("write auxiliary");
    let mut seed = ProjectImportStore::begin_write(&project_root).expect("seed project registry");
    seed.registry_mut()
        .register_authored_source("assets/shared.auxiliary", "AuxiliaryAsset")
        .expect("register auxiliary without an importer");
    seed.commit().expect("publish seeded registry");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish claimed graph");
    let consumer = asset_dir.join("consumer.selectconsumer");
    std::fs::write(&consumer, b"asset-dependency-auxiliary").expect("write new consumer");
    let cancellation = ImportBatchCancellation::new();
    let mut planned = None;
    let mut progress = |event| {
        if let ImportBatchProgress::Planned { actions } = event {
            planned = Some(
                actions
                    .into_iter()
                    .map(|action| action.source_path)
                    .collect::<Vec<_>>(),
            );
            cancellation.cancel();
        }
    };
    let mut reporter = crate::pipeline::ImportBatchProgressReporter::new(&cancellation, &mut progress);
    let mut transaction = service.begin().expect("begin selected batch transaction");

    let completion = transaction
        .import_files_with_progress(
            std::slice::from_ref(&consumer),
            ImportOptions::default(),
            &mut reporter,
        )
        .expect("plan new consumer through the published claim owner");

    assert_eq!(
        planned,
        Some(vec![
            "assets/consumer.selectconsumer".to_string(),
            "assets/owner.selectowner".to_string(),
        ])
    );
    assert!(matches!(completion, crate::pipeline::ImportBatchRun::Cancelled));
    drop(transaction);
    assert!(
        ProjectImportStore::open(&project_root)
            .expect("open unchanged generation")
            .registry()
            .lookup_by_path("assets/consumer.selectconsumer")
            .is_none()
    );
}

#[test]
fn importable_unclaimed_input_retains_itself_and_ordinary_consumers() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let consumer = asset_dir.join("consumer.selectconsumer");
    let shared = asset_dir.join("shared.txt");
    std::fs::write(&consumer, b"consumer").expect("write consumer");
    std::fs::write(&shared, b"shared").expect("write shared");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish authoritative graph");
    std::fs::write(&shared, b"changed shared").expect("change shared input");
    let cancellation = ImportBatchCancellation::new();
    let mut progress = Vec::new();

    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&shared),
            ImportOptions::default(),
            &cancellation,
            |event| progress.push(event),
        )
        .expect("import direct source and ordinary consumers");
    let ImportBatchCompletion::Published { outcomes, .. } = completion else {
        panic!("unclaimed input selection must publish");
    };

    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["consumer.selectconsumer", "shared.txt"]
    );
    assert!(outcomes.iter().all(|outcome| outcome.executed));
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::PlanExpanded { source_paths } => Some(source_paths.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [vec![
            "assets/consumer.selectconsumer".to_string(),
            "assets/shared.txt".to_string(),
        ]]
    );
}

#[test]
fn selected_batch_rejects_unknown_auxiliary_input() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let unknown = asset_dir.join("unknown.auxiliary");
    std::fs::write(&unknown, b"unknown").expect("write unknown input");
    let service = fixture_service_with_packages(&project_root, [], WorkerPoolConfig::default());
    let cancellation = ImportBatchCancellation::new();

    let error = service
        .import_files_with_progress(
            std::slice::from_ref(&unknown),
            ImportOptions::default(),
            &cancellation,
            |_| {},
        )
        .expect_err("unknown auxiliary input must fail");

    assert_eq!(error.kind(), ImportFailureKind::InvalidInput);
    assert!(error.message().contains("no published import owner"));
    assert!(ProjectImportStore::open(&project_root)
        .expect("open unchanged project")
        .generation_sha256()
        .is_none());
}

#[test]
fn selected_batch_reports_authoritative_owners_before_analysis_failure() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let owner = asset_dir.join("owner.selectowner");
    let consumer = asset_dir.join("consumer.selectconsumer");
    let shared = asset_dir.join("shared.txt");
    std::fs::write(&owner, b"owner").expect("write owner");
    std::fs::write(&consumer, b"consumer").expect("write consumer");
    std::fs::write(&shared, b"shared").expect("write shared");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish authoritative graph");
    std::fs::remove_file(&owner).expect("remove reachable owner");
    let cancellation = ImportBatchCancellation::new();
    let mut progress = Vec::new();

    let error = service
        .import_files_with_progress(
            std::slice::from_ref(&shared),
            ImportOptions::default(),
            &cancellation,
            |event| progress.push(event),
        )
        .expect_err("missing owner must fail analysis preparation");

    assert_eq!(error.kind(), ImportFailureKind::SourceNotFound);
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::PlanExpanded { source_paths } => Some(source_paths.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [vec![
            "assets/consumer.selectconsumer".to_string(),
            "assets/owner.selectowner".to_string(),
            "assets/shared.txt".to_string(),
        ]]
    );
}

#[test]
fn selected_new_primary_emits_each_iterative_prerequisite_expansion() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let root = asset_dir.join("a-root.chain");
    let middle = asset_dir.join("b-middle.chain");
    let leaf = asset_dir.join("c-leaf.chain");
    std::fs::write(&middle, b"middle").expect("write middle");
    std::fs::write(&leaf, b"leaf").expect("write leaf");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_DEPENDENCY_CHAIN],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish prerequisite graph");
    std::fs::write(&root, b"root").expect("write new primary");
    let cancellation = ImportBatchCancellation::new();
    let mut progress = Vec::new();

    service
        .import_files_with_progress(
            std::slice::from_ref(&root),
            ImportOptions::default(),
            &cancellation,
            |event| progress.push(event),
        )
        .expect("import new primary and prerequisites");

    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::PlanExpanded { source_paths } => Some(source_paths.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            vec!["assets/a-root.chain".to_string()],
            vec![
                "assets/a-root.chain".to_string(),
                "assets/b-middle.chain".to_string(),
            ],
            vec![
                "assets/a-root.chain".to_string(),
                "assets/b-middle.chain".to_string(),
                "assets/c-leaf.chain".to_string(),
            ],
        ]
    );
}

#[test]
fn single_file_import_publishes_dependency_expansion_and_returns_requested_primary() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let root = asset_dir.join("a-root.chain");
    let middle = asset_dir.join("b-middle.chain");
    let leaf = asset_dir.join("c-leaf.chain");
    std::fs::write(&root, b"root").expect("write root");
    std::fs::write(&middle, b"middle").expect("write middle");
    std::fs::write(&leaf, b"leaf").expect("write leaf");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_DEPENDENCY_CHAIN],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish authoritative graph");

    std::fs::write(&leaf, b"changed leaf").expect("change leaf");
    let outcome = service.import_file(&leaf).expect("import selected leaf");
    assert_eq!(outcome.source_path, "c-leaf.chain");
    assert!(outcome.executed);

    let snapshot = ProjectImportStore::open(&project_root).expect("open expanded generation");
    let root_id = snapshot
        .registry()
        .lookup_by_path("assets/a-root.chain")
        .expect("root entry")
        .id();
    let middle_id = snapshot
        .registry()
        .lookup_by_path("assets/b-middle.chain")
        .expect("middle entry")
        .id();
    assert_eq!(
        std::fs::read(
            snapshot
                .output_path(&ImportTarget::default(), root_id)
                .unwrap()
                .expect("root output"),
        )
        .unwrap(),
        b"root:middle:changed leaf"
    );
    assert_eq!(
        std::fs::read(
            snapshot
                .output_path(&ImportTarget::default(), middle_id)
                .unwrap()
                .expect("middle output"),
        )
        .unwrap(),
        b"middle:changed leaf"
    );
}

#[test]
fn dependency_index_for_generation_reads_the_exact_immutable_graph() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    std::fs::write(asset_dir.join("owner.selectowner"), b"owner").expect("write owner");
    std::fs::write(asset_dir.join("first.selectconsumer"), b"first").expect("write consumer");
    std::fs::write(asset_dir.join("shared.txt"), b"shared").expect("write shared");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish first graph");
    let first_generation = ProjectImportStore::open(&project_root)
        .expect("open first generation")
        .generation_sha256()
        .cloned()
        .expect("first generation digest");
    let first_index = service
        .dependency_index_for_generation(&first_generation)
        .expect("read first graph");

    std::fs::write(asset_dir.join("second.selectconsumer"), b"second")
        .expect("write second consumer");
    service.import_all().expect("publish second graph");
    let current_index = service.dependency_index().expect("read current graph");

    assert_eq!(
        first_index.get("assets/shared.txt"),
        Some(&vec![
            "assets/first.selectconsumer".to_string(),
            "assets/owner.selectowner".to_string(),
        ])
    );
    assert_eq!(
        current_index.get("assets/shared.txt"),
        Some(&vec![
            "assets/first.selectconsumer".to_string(),
            "assets/owner.selectowner".to_string(),
            "assets/second.selectconsumer".to_string(),
        ])
    );
    assert_eq!(
        service
            .dependency_index_for_generation(&first_generation)
            .expect("reread first immutable graph"),
        first_index
    );
}

#[test]
fn rejected_claimed_single_file_can_be_caught_without_committing_owner_work() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    std::fs::write(asset_dir.join("owner.selectowner"), b"owner").expect("write owner");
    std::fs::write(asset_dir.join("consumer.selectconsumer"), b"consumer")
        .expect("write consumer");
    let shared = asset_dir.join("shared.txt");
    std::fs::write(&shared, b"shared").expect("write shared");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish authoritative graph");
    let baseline = ProjectImportStore::open(&project_root)
        .expect("open baseline")
        .generation_sha256()
        .cloned()
        .expect("baseline digest");
    let baseline_count = generation_count(&project_root);
    std::fs::write(&shared, b"changed").expect("change claimed input");

    let mut transaction = service.begin().expect("begin transaction");
    let error = transaction
        .import_file(&shared)
        .expect_err("claimed input is not a single-file primary");
    assert_eq!(error.kind(), ImportFailureKind::InvalidAction);
    assert_eq!(
        transaction.commit().expect("commit unchanged transaction"),
        baseline
    );
    assert_eq!(generation_count(&project_root), baseline_count);
}

#[test]
fn new_selected_dependency_publishes_through_published_claim_owner() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let owner = asset_dir.join("owner.selectowner");
    let shared = asset_dir.join("shared.auxiliary");
    std::fs::write(&owner, b"claim auxiliary").expect("write owner");
    std::fs::write(&shared, b"shared").expect("write auxiliary");
    let mut seed = ProjectImportStore::begin_write(&project_root).expect("seed project registry");
    seed.registry_mut()
        .register_authored_source("assets/shared.auxiliary", "AuxiliaryAsset")
        .expect("register auxiliary without an importer");
    seed.commit().expect("publish seeded registry");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish claimed graph");

    let consumer = asset_dir.join("consumer.selectconsumer");
    std::fs::write(&consumer, b"asset-dependency-auxiliary").expect("write new consumer");
    let cancellation = ImportBatchCancellation::new();
    let mut planned = None;
    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&consumer),
            ImportOptions::default(),
            &cancellation,
            |event| {
                if let ImportBatchProgress::Planned { actions } = event {
                    planned = Some(
                        actions
                            .into_iter()
                            .map(|action| action.source_path)
                            .collect::<Vec<_>>(),
                    );
                }
            },
        )
        .expect("import new consumer through the published claim owner");

    assert_eq!(
        planned,
        Some(vec![
            "assets/consumer.selectconsumer".to_string(),
            "assets/owner.selectowner".to_string(),
        ])
    );
    let ImportBatchCompletion::Published { outcomes, .. } = completion else {
        panic!("selected dependency batch must publish");
    };
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| (outcome.source_path.as_str(), outcome.executed))
            .collect::<Vec<_>>(),
        [
            ("owner.selectowner", false),
            ("consumer.selectconsumer", true),
        ]
    );
    let snapshot = ProjectImportStore::open(&project_root).expect("open published generation");
    let consumer_id = snapshot
        .registry()
        .lookup_by_path("assets/consumer.selectconsumer")
        .expect("consumer entry")
        .id();
    assert!(snapshot
        .manifest(&ImportTarget::default())
        .expect("target manifest")
        .output(consumer_id)
        .is_some());
}

#[test]
fn selected_dependency_on_claimed_importer_source_publishes_through_owner() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let owner = asset_dir.join("owner.selectowner");
    let shared = asset_dir.join("shared.txt");
    let first = asset_dir.join("first.selectconsumer");
    std::fs::write(&owner, b"owner").expect("write owner");
    std::fs::write(&shared, b"shared").expect("write shared");
    std::fs::write(&first, b"asset-dependency").expect("write first consumer");

    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SELECTION_GRAPH],
        WorkerPoolConfig::default(),
    );
    service.import_all().expect("publish claimed dependency graph");

    let second = asset_dir.join("second.selectconsumer");
    std::fs::write(&second, b"asset-dependency").expect("write second consumer");
    let outcome = service
        .import_file(&second)
        .expect("import selected consumer of claimed importer source");
    assert_eq!(outcome.source_path, "second.selectconsumer");
    assert!(outcome.executed);

    let snapshot = ProjectImportStore::open(&project_root).expect("open published generation");
    let shared_key = acacia_asset::AssetKey::project("assets/shared.txt").unwrap();
    let manifest = snapshot.manifest(&ImportTarget::default()).expect("target manifest");
    assert!(manifest.get(&shared_key).is_none());
    assert!(manifest.output(outcome.asset_id).is_some());
}

#[test]
fn selected_batch_classifies_missing_selected_source_as_source_not_found() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let missing = asset_dir.join("missing.txt");

    let service = fixture_service_with_packages(&project_root, [], WorkerPoolConfig::default());
    let cancellation = ImportBatchCancellation::new();
    let error = service
        .import_files_with_progress(
            std::slice::from_ref(&missing),
            ImportOptions::default(),
            &cancellation,
            |_| {},
        )
        .expect_err("missing selected file must fail preparation");

    assert_eq!(error.phase(), ImportFailurePhase::Preparation);
    assert_eq!(error.kind(), ImportFailureKind::SourceNotFound);
}
