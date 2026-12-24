#[test]
fn selected_batch_uses_published_graph_and_ignores_unrelated_malformed_source() {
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
    std::fs::write(&middle, b"changed middle").expect("change selected source");
    let unselected = asset_dir.join("unrelated.chain");
    std::fs::write(&unselected, b"malformed").expect("write malformed unrelated source");

    let cancellation = ImportBatchCancellation::new();
    let mut progress = Vec::new();
    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&middle),
            ImportOptions::default(),
            &cancellation,
            |event| progress.push(event),
        )
        .expect("import selected dependency subgraph");
    let ImportBatchCompletion::Published { outcomes, .. } = completion else {
        panic!("selected dependency batch must publish");
    };

    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["c-leaf.chain", "b-middle.chain", "a-root.chain"]
    );
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::ActionStarted { action } => {
                    Some((action.index, action.source_path.as_str()))
                }
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            (2, "assets/c-leaf.chain"),
            (1, "assets/b-middle.chain"),
            (0, "assets/a-root.chain")
        ]
    );
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::ActionCompleted {
                    action,
                    completed,
                    total,
                    completion,
                } => Some((action.index, *completed, *total, *completion)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            (2, 1, 3, ImportBatchActionCompletion::Skipped),
            (1, 2, 3, ImportBatchActionCompletion::Executed),
            (0, 3, 3, ImportBatchActionCompletion::Skipped),
        ]
    );
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::PlanExpanded { source_paths } => Some(source_paths.as_slice()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [vec![
            "assets/a-root.chain".to_string(),
            "assets/b-middle.chain".to_string(),
            "assets/c-leaf.chain".to_string(),
        ]]
    );
    assert_eq!(
        progress
            .iter()
            .find_map(|event| match event {
                ImportBatchProgress::Planned { actions } => Some(
                    actions
                        .iter()
                        .map(|action| action.source_path.as_str())
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .expect("planned progress"),
        [
            "assets/a-root.chain",
            "assets/b-middle.chain",
            "assets/c-leaf.chain",
        ]
    );

    let snapshot = ProjectImportStore::open(&project_root).expect("open selected generation");
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/a-root.chain")
        .is_some());
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/b-middle.chain")
        .is_some());
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/c-leaf.chain")
        .is_some());
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/unrelated.chain")
        .is_none());
}

#[test]
fn cancelling_an_active_selected_batch_drains_workers_without_publishing() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let baseline = asset_dir.join("baseline.txt");
    let active = asset_dir.join("active.supervisor");
    let after = asset_dir.join("z-after.supervisor");
    std::fs::write(&baseline, b"baseline").expect("write baseline");
    std::fs::write(&active, b"sleep:500").expect("write active source");
    std::fs::write(&after, b"sleep:50").expect("write queued source");

    let config = WorkerPoolConfig::new(
        std::num::NonZeroUsize::new(1).expect("one worker"),
        Duration::from_secs(10),
        Duration::from_secs(10),
        Duration::from_secs(5),
        Duration::from_secs(2),
    )
    .expect("worker config");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SUPERVISOR_PROBE],
        config,
    );
    service.import_file(&baseline).expect("publish baseline");
    let baseline_snapshot = ProjectImportStore::open(&project_root).expect("open baseline");
    let baseline_generation = baseline_snapshot
        .generation_sha256()
        .cloned()
        .expect("baseline generation");
    let baseline_generation_count = generation_count(&project_root);

    let cancellation = ImportBatchCancellation::new();
    let import_cancellation = cancellation.clone();
    let progress = Arc::new(Mutex::new(Vec::new()));
    let import_progress = Arc::clone(&progress);
    let import_service = service.clone();
    let import_active = active.clone();
    let import_after = after.clone();
    let worker = std::thread::spawn(move || {
        import_service.import_files_with_progress(
            &[import_active, import_after],
            ImportOptions::default(),
            &import_cancellation,
            |event| import_progress.lock().unwrap().push(event),
        )
    });

    let entered = active.with_extension("entered");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !entered.exists() {
        assert!(
            Instant::now() < deadline,
            "selected import worker did not enter execution"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cancellation.cancel();

    assert_eq!(
        worker.join().expect("join selected import").unwrap(),
        ImportBatchCompletion::Cancelled
    );
    assert!(
        active.with_extension("completed").exists(),
        "active worker must be drained instead of abandoned"
    );
    assert!(!after.with_extension("entered").exists());
    assert!(!after.with_extension("completed").exists());
    let progress = progress.lock().unwrap();
    assert_eq!(
        progress
            .iter()
            .filter_map(|event| match event {
                ImportBatchProgress::ActionStarted { action } => Some(action.source_path.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        ["assets/active.supervisor"]
    );
    assert!(!progress.iter().any(|event| matches!(
        event,
        ImportBatchProgress::ActionCompleted { .. }
            | ImportBatchProgress::Publishing { .. }
            | ImportBatchProgress::Published { .. }
    )));

    let snapshot = ProjectImportStore::open(&project_root).expect("reopen baseline generation");
    assert_eq!(snapshot.generation_sha256(), Some(&baseline_generation));
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/active.supervisor")
        .is_none());
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/z-after.supervisor")
        .is_none());
    assert_eq!(generation_count(&project_root), baseline_generation_count);
}

#[test]
fn an_importer_cancelled_mid_execute_makes_the_batch_report_cancelled_without_completing_the_action()
{
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let source = asset_dir.join("active.supervisor");
    std::fs::write(&source, b"cancel").expect("write cancellation-aware source");

    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SUPERVISOR_PROBE],
        WorkerPoolConfig::default(),
    );
    let cancellation = ImportBatchCancellation::new();
    let import_cancellation = cancellation.clone();
    let progress = Arc::new(Mutex::new(Vec::new()));
    let import_progress = Arc::clone(&progress);
    let import_service = service.clone();
    let import_source = source.clone();
    let worker = std::thread::spawn(move || {
        import_service.import_files_with_progress(
            &[import_source],
            ImportOptions::default(),
            &import_cancellation,
            |event| import_progress.lock().unwrap().push(event),
        )
    });

    wait_for_path(&source.with_extension("entered"));
    cancellation.cancel();

    assert_eq!(
        worker.join().expect("join cancelled import").unwrap(),
        ImportBatchCompletion::Cancelled
    );
    assert!(source.with_extension("cancelled").exists());
    assert!(!source.with_extension("completed").exists());
    assert!(!progress.lock().unwrap().iter().any(|event| matches!(
        event,
        ImportBatchProgress::ActionCompleted { .. }
            | ImportBatchProgress::Publishing { .. }
            | ImportBatchProgress::Published { .. }
    )));
    let snapshot = ProjectImportStore::open(&project_root).expect("open cancelled project");
    assert!(snapshot.generation_sha256().is_none());
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/active.supervisor")
        .is_none());
}

fn wait_for_path(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "path did not appear: {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn progress_callback_can_reenter_project_service_without_deadlock() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let source = asset_dir.join("reentrant.supervisor");
    std::fs::write(&source, b"sleep:500").expect("write source");

    let config = WorkerPoolConfig::new(
        std::num::NonZeroUsize::new(1).expect("one worker"),
        Duration::from_secs(10),
        Duration::from_secs(10),
        Duration::from_secs(5),
        Duration::from_secs(2),
    )
    .expect("worker config");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SUPERVISOR_PROBE],
        config,
    );
    let entered = source.with_extension("entered");
    let import_service = service.clone();
    let callback_service = service.clone();
    let (result_sender, result_receiver) = std::sync::mpsc::channel();
    let import = std::thread::spawn(move || {
        let caller_thread = std::thread::current().id();
        let cancellation = ImportBatchCancellation::new();
        let mut reentered = false;
        let completion = import_service.import_files_with_progress(
            std::slice::from_ref(&source),
            ImportOptions::default(),
            &cancellation,
            |event| {
                assert_eq!(std::thread::current().id(), caller_thread);
                if !reentered && matches!(event, ImportBatchProgress::ActionStarted { .. }) {
                    reentered = true;
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !entered.exists() {
                        assert!(
                            Instant::now() < deadline,
                            "slow import action did not enter execution"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    drop(
                        callback_service
                            .begin()
                            .expect("progress callback reenters locked project service"),
                    );
                }
            },
        );
        result_sender
            .send((completion, reentered))
            .expect("test receiver remains available");
    });

    let (completion, reentered) = result_receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("reentrant progress callback must not deadlock");
    import.join().expect("join reentrant import");
    assert!(reentered);
    assert!(matches!(
        completion.expect("import with reentrant progress callback"),
        ImportBatchCompletion::Published { .. }
    ));
}

#[test]
fn progress_callback_panic_before_publication_cancels_drains_and_resumes_unwind() {
    const SENTINEL: &str = "progress callback panic before publication";

    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let baseline = asset_dir.join("baseline.txt");
    let active = asset_dir.join("active.supervisor");
    std::fs::write(&baseline, b"baseline").expect("write baseline");
    std::fs::write(&active, b"sleep:500").expect("write active source");

    let config = WorkerPoolConfig::new(
        std::num::NonZeroUsize::new(1).expect("one worker"),
        Duration::from_secs(10),
        Duration::from_secs(10),
        Duration::from_secs(5),
        Duration::from_secs(2),
    )
    .expect("worker config");
    let service = fixture_service_with_packages(
        &project_root,
        [crate::worker::test_importers::PACKAGE_SUPERVISOR_PROBE],
        config,
    );
    service.import_file(&baseline).expect("publish baseline");
    let baseline_snapshot = ProjectImportStore::open(&project_root).expect("open baseline");
    let baseline_generation = baseline_snapshot
        .generation_sha256()
        .cloned()
        .expect("baseline generation");
    let baseline_generation_count = generation_count(&project_root);

    let entered = active.with_extension("entered");
    let completed = active.with_extension("completed");
    let cancellation = ImportBatchCancellation::new();
    let mut callbacks = Vec::new();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        service.import_files_with_progress(
            std::slice::from_ref(&active),
            ImportOptions::default(),
            &cancellation,
            |event| {
                let action_started = matches!(event, ImportBatchProgress::ActionStarted { .. });
                callbacks.push(event);
                if action_started {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !entered.exists() {
                        assert!(
                            Instant::now() < deadline,
                            "slow import action did not enter execution"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    std::panic::panic_any(SENTINEL);
                }
            },
        )
    }))
    .expect_err("progress callback panic must resume after the import child joins");

    assert_panic_payload(panic, SENTINEL);
    assert!(cancellation.is_cancelled());
    assert!(entered.exists());
    assert!(completed.exists(), "active import action must be drained");
    assert!(matches!(
        callbacks.last(),
        Some(ImportBatchProgress::ActionStarted { .. })
    ));
    assert!(!callbacks.iter().any(|event| matches!(
        event,
        ImportBatchProgress::ActionCompleted { .. }
            | ImportBatchProgress::Publishing { .. }
            | ImportBatchProgress::Published { .. }
    )));

    let snapshot = ProjectImportStore::open(&project_root).expect("reopen baseline generation");
    assert_eq!(snapshot.generation_sha256(), Some(&baseline_generation));
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/baseline.txt")
        .is_some());
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/active.supervisor")
        .is_none());
    assert_eq!(generation_count(&project_root), baseline_generation_count);
    drop(
        service
            .begin()
            .expect("pipeline lock is reusable after callback panic"),
    );
}

#[test]
fn progress_callback_panic_on_published_preserves_committed_generation() {
    const SENTINEL: &str = "progress callback panic on published";

    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let source = asset_dir.join("published-panic.txt");
    std::fs::write(&source, b"published").expect("write source");

    let service = fixture_service_with_packages(&project_root, [], WorkerPoolConfig::default());
    let cancellation = ImportBatchCancellation::new();
    let mut published_generation = None;
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        service.import_files_with_progress(
            std::slice::from_ref(&source),
            ImportOptions::default(),
            &cancellation,
            |event| {
                if let ImportBatchProgress::Published {
                    generation_sha256, ..
                } = event
                {
                    published_generation = Some(generation_sha256);
                    std::panic::panic_any(SENTINEL);
                }
            },
        )
    }))
    .expect_err("published callback panic must resume after the import child joins");

    assert_panic_payload(panic, SENTINEL);
    assert!(cancellation.is_cancelled());
    let published_generation = published_generation.expect("published progress digest");
    let snapshot = ProjectImportStore::open(&project_root).expect("open published generation");
    assert_eq!(snapshot.generation_sha256(), Some(&published_generation));
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/published-panic.txt")
        .is_some());
    drop(
        service
            .begin()
            .expect("pipeline lock is reusable after published callback panic"),
    );
}

#[test]
fn cancelling_from_published_callback_still_returns_published() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let source = asset_dir.join("published-cancel.txt");
    std::fs::write(&source, b"published").expect("write source");

    let service = fixture_service_with_packages(&project_root, [], WorkerPoolConfig::default());
    let cancellation = ImportBatchCancellation::new();
    let mut progress_generation = None;
    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&source),
            ImportOptions::default(),
            &cancellation,
            |event| {
                if let ImportBatchProgress::Published {
                    generation_sha256, ..
                } = event
                {
                    progress_generation = Some(generation_sha256);
                    cancellation.cancel();
                }
            },
        )
        .expect("published callback cancellation keeps the published result");

    assert!(cancellation.is_cancelled());
    let progress_generation = progress_generation.expect("published progress digest");
    let ImportBatchCompletion::Published {
        generation_sha256, ..
    } = completion
    else {
        panic!("publication remains authoritative after its callback");
    };
    assert_eq!(generation_sha256, progress_generation);
    let snapshot = ProjectImportStore::open(&project_root).expect("open published generation");
    assert_eq!(snapshot.generation_sha256(), Some(&generation_sha256));
    assert!(snapshot
        .registry()
        .lookup_by_path("assets/published-cancel.txt")
        .is_some());
}

/// A published batch names the generation it was built on, the store's
/// head when it began.
#[test]
fn a_published_batch_reports_the_generation_it_was_built_on() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let service = fixture_service_with_packages(&project_root, [], WorkerPoolConfig::default());
    let publish = |name: &str| {
        let source = asset_dir.join(name);
        std::fs::write(&source, name).expect("write source");
        let completion = service
            .import_files_with_progress(
                std::slice::from_ref(&source),
                ImportOptions::default(),
                &ImportBatchCancellation::new(),
                |_| {},
            )
            .expect("import source");
        let ImportBatchCompletion::Published {
            generation_sha256,
            base_generation_sha256,
            ..
        } = completion
        else {
            panic!("the batch publishes");
        };
        (generation_sha256, base_generation_sha256)
    };

    let head = || {
        ProjectImportStore::open(&project_root)
            .ok()
            .and_then(|store| store.generation_sha256().cloned())
    };
    let before = head();
    let (first, first_base) = publish("first.txt");
    assert_eq!(first_base, before);
    assert_ne!(Some(&first), before.as_ref());
    let (second, second_base) = publish("second.txt");
    assert_eq!(second_base, Some(first));
    assert_eq!(head(), Some(second));
}

fn fixture_service_with_packages(
    project_root: &Path,
    packages: impl IntoIterator<Item = &'static str>,
    config: WorkerPoolConfig,
) -> ProjectImportService {
    let mut enabled_packages = std::collections::BTreeSet::from(["acacia-core".to_owned()]);
    enabled_packages.extend(packages.into_iter().map(str::to_owned));
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        ImportTarget::default(),
        enabled_packages.into_iter().collect(),
        Vec::new(),
    )
    .expect("fixture initialization");
    ProjectImportService::fixture(
        project_root,
        &fixture_worker_path(),
        &initialization,
        config,
    )
    .expect("start fixture project service")
}

fn generation_count(project_root: &Path) -> usize {
    std::fs::read_dir(project_root.join("caches/imports/generations"))
        .expect("read generation directory")
        .count()
}

fn assert_panic_payload(payload: Box<dyn std::any::Any + Send>, expected: &'static str) {
    assert_eq!(
        payload.downcast_ref::<&'static str>().copied(),
        Some(expected)
    );
}

#[test]
fn import_all_report_captures_phase_action_and_worker_spawn_telemetry() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    std::fs::write(asset_dir.join("a.txt"), b"hello telemetry").expect("write asset");

    let service = fixture_service_with_packages(&project_root, [], WorkerPoolConfig::default());
    let (outcomes, first_report) = service.import_all_report().expect("first import report");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(first_report.executed_count, 1);
    assert_eq!(first_report.skipped_count, 0);
    assert_eq!(first_report.worker_spawns, 1);
    assert!(first_report.planning_ms >= 0.0);
    assert!(first_report.publish_ms >= 0.0);
    assert!(first_report.total_ms >= 0.0);
    assert_eq!(first_report.actions.len(), 1);
    assert_eq!(first_report.actions[0].source_path, "a.txt");
    assert!(!first_report.actions[0].cache_hit);
    assert!(first_report.actions[0].output_bytes > 0);
    assert!(first_report.actions[0].duration_ms >= 0.0);

    let (second_outcomes, second_report) = service.import_all_report().expect("second import report");
    assert_eq!(second_outcomes.len(), 1);
    assert_eq!(second_report.executed_count, 0);
    assert_eq!(second_report.skipped_count, 1);
    assert_eq!(second_report.worker_spawns, 0);
    assert_eq!(second_report.actions.len(), 1);
    assert!(!second_report.actions[0].cache_hit);
    assert_eq!(second_report.actions[0].output_bytes, first_report.actions[0].output_bytes);
}
