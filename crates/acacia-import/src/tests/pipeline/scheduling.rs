fn worker_pipeline(
    asset_dir: &std::path::Path,
    project_root: &std::path::Path,
    max_workers: usize,
) -> ImportPipeline {
    let config = crate::worker::WorkerPoolConfig::new(
        std::num::NonZeroUsize::new(max_workers).unwrap(),
        std::time::Duration::from_secs(10),
        std::time::Duration::from_secs(10),
        std::time::Duration::from_secs(5),
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    pipeline_with_packages_and_config(
        asset_dir,
        project_root,
        acacia_asset::ImportTarget::default(),
        [SupervisorProbeImporter.package()],
        config,
    )
}

#[test]
fn importer_updates_reach_the_batch_callback_in_order_between_start_and_completion() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    fs::write(asset_dir.join("asset.progress"), b"source").unwrap();

    let mut pipeline = pipeline_with_importer(
        &asset_dir,
        &project_root,
        ProgressReportingImporter,
    );
    let cancellation = ImportBatchCancellation::new();
    let mut progress = Vec::new();
    let run = {
        let mut callback = |event| progress.push(event);
        let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut callback);
        pipeline
            .import_all_with_progress(&mut reporter)
            .expect("progress-reporting import batch")
    };
    assert!(matches!(run, ImportBatchRun::Completed(_)));

    let action_events = progress
        .into_iter()
        .filter(|event| {
            matches!(
                event,
                ImportBatchProgress::ActionStarted { .. }
                    | ImportBatchProgress::ActionAdvanced { .. }
                    | ImportBatchProgress::ActionCompleted { .. }
            )
        })
        .collect::<Vec<_>>();
    let action = match &action_events[0] {
        ImportBatchProgress::ActionStarted { action } => action.clone(),
        event => panic!("first action event was not started: {event:?}"),
    };
    assert_eq!(
        action_events,
        vec![
            ImportBatchProgress::ActionStarted {
                action: action.clone(),
            },
            ImportBatchProgress::ActionAdvanced {
                action: action.clone(),
                update: acacia_asset::ImportProgressUpdate::new("preparing", 1, Some(2))
                    .unwrap(),
            },
            ImportBatchProgress::ActionAdvanced {
                action: action.clone(),
                update: acacia_asset::ImportProgressUpdate::new("writing", 2, Some(2)).unwrap(),
            },
            ImportBatchProgress::ActionCompleted {
                action,
                completed: 1,
                total: 1,
                completion: ImportBatchActionCompletion::Executed,
            },
        ]
    );

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn scheduler_overlaps_ready_actions_and_preserves_outcome_order() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    fs::write(
        asset_dir.join("a.supervisor"),
        b"barrier:b.supervisor:250",
    )
    .unwrap();
    fs::write(
        asset_dir.join("b.supervisor"),
        b"barrier:a.supervisor:0",
    )
    .unwrap();

    let mut pipeline = worker_pipeline(&asset_dir, &project_root, 2);
    let outcomes = pipeline.import_all().expect("parallel import batch");

    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        vec!["a.supervisor", "b.supervisor"]
    );
    let worker_pids = outcomes
        .iter()
        .map(|outcome| {
            fs::read_to_string(resolved_output_path(&pipeline, outcome.asset_id))
                .expect("worker pid output")
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(worker_pids.len(), 2);

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn scheduler_restores_nonempty_prebatch_state_after_parallel_failure() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let baseline_path = asset_dir.join("baseline.supervisor");
    fs::write(&baseline_path, b"success").unwrap();

    let mut pipeline = worker_pipeline(&asset_dir, &project_root, 3);
    let baseline = pipeline
        .import_file(&baseline_path)
        .expect("seed baseline import");
    let baseline_entry = pipeline
        .registry()
        .lookup(baseline.asset_id)
        .expect("baseline registry entry")
        .clone();
    let baseline_key = acacia_asset::AssetKey::project("baseline.supervisor").unwrap();
    let baseline_record = pipeline
        .manifest()
        .get(&baseline_key)
        .expect("baseline manifest record")
        .clone();

    fs::write(asset_dir.join("a.supervisor"), b"success").unwrap();
    fs::write(asset_dir.join("m.supervisor"), b"sleep:500").unwrap();
    fs::write(asset_dir.join("z.supervisor"), b"abort-after:250").unwrap();

    let error = pipeline
        .import_all()
        .expect_err("worker crash must fail the batch");

    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::ImporterUnavailable
    );
    assert_eq!(pipeline.registry().all_entries(), [baseline_entry]);
    assert_eq!(pipeline.manifest().len(), 1);
    assert_eq!(pipeline.manifest().get(&baseline_key), Some(&baseline_record));
    for source in ["a.supervisor", "m.supervisor", "z.supervisor"] {
        let key = acacia_asset::AssetKey::project(source).unwrap();
        assert!(pipeline.registry().lookup_by_key(&key).is_none());
        assert!(pipeline.manifest().get(&key).is_none());
    }
    assert!(asset_dir.join("m.completed").exists());
    assert!(asset_dir.join("z.attempts").exists());

    fs::remove_dir_all(&project_root).ok();
}
