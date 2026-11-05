use std::path::Path;
use std::time::Duration;

use acacia_editor::session::EditorJobId;
use acacia_import::{
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ProjectImportService,
};

use super::events::ImportWorkerMessage;
use super::pending::ImportDependencyIndex;
use super::test_support::fixture_project_import_service;
use super::workers::spawn_import_worker;

fn fixture_project(sources: &[(&str, &str)]) -> (tempfile::TempDir, ProjectImportService) {
    let project = tempfile::tempdir().expect("create project temp dir");
    let project_dir = project.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"watcher-batch\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n",
    )
    .expect("write project manifest");
    let assets = project_dir.join("assets");
    std::fs::create_dir_all(&assets).expect("create assets directory");
    for (name, contents) in sources {
        std::fs::write(assets.join(name), contents).expect("write import source");
    }
    let service = fixture_project_import_service(project_dir);
    service
        .begin()
        .expect("begin baseline generation")
        .commit()
        .expect("publish baseline generation");
    (project, service)
}

fn published_generation_count(project_dir: &Path) -> usize {
    let generations = acacia_asset::ProjectImportStore::open(project_dir)
        .expect("open project import store")
        .root()
        .join("generations");
    std::fs::read_dir(generations).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .count()
    })
}

fn run_batch(
    service: &ProjectImportService,
    cancellation: ImportBatchCancellation,
    batch: &[&str],
) -> (
    Vec<ImportBatchProgress>,
    ImportBatchCompletion,
    Option<Result<ImportDependencyIndex, String>>,
) {
    run_batch_with_options(service, cancellation, batch, ImportOptions::default())
}

fn run_batch_with_options(
    service: &ProjectImportService,
    cancellation: ImportBatchCancellation,
    batch: &[&str],
    options: ImportOptions,
) -> (
    Vec<ImportBatchProgress>,
    ImportBatchCompletion,
    Option<Result<ImportDependencyIndex, String>>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let job_id = EditorJobId::from_u64(45);
    let worker = spawn_import_worker(
        tx,
        job_id,
        service.clone(),
        cancellation,
        batch.iter().map(|path| (*path).to_string()).collect(),
        options,
    );

    match rx
        .recv_timeout(Duration::from_secs(5))
        .expect("receive worker start")
    {
        ImportWorkerMessage::Started {
            job_id: started_job,
            count,
        } => {
            assert_eq!(started_job, job_id);
            assert_eq!(count, batch.len());
        }
        _ => panic!("worker must report its start before progress"),
    }

    let mut progress = Vec::new();
    let terminal = loop {
        match rx
            .recv_timeout(Duration::from_secs(5))
            .expect("receive worker progress or completion")
        {
            ImportWorkerMessage::Progress {
                job_id: progress_job,
                progress: event,
            } => {
                assert_eq!(progress_job, job_id);
                progress.push(event);
            }
            ImportWorkerMessage::Completed {
                job_id: completed_job,
                completion,
                dependency_index,
            } => {
                assert_eq!(completed_job, job_id);
                break (completion, dependency_index);
            }
            ImportWorkerMessage::ImportFailed { failure, .. } => {
                panic!("batch failed: {failure}")
            }
            ImportWorkerMessage::WorkerFailed { error, .. } => {
                panic!("worker failed: {error}")
            }
            _ => panic!("worker sent an unrelated message"),
        }
    };
    worker.join().expect("join import worker");
    (progress, terminal.0, terminal.1)
}

#[test]
fn a_forced_batch_reruns_the_importer_that_an_unforced_batch_skips() {
    let (_project, service) = fixture_project(&[("first.txt", "first")]);
    let executed = |options| {
        let (_, completion, _) = run_batch_with_options(
            &service,
            ImportBatchCancellation::new(),
            &["assets/first.txt"],
            options,
        );
        let ImportBatchCompletion::Published { outcomes, .. } = completion else {
            panic!("the batch was never cancelled");
        };
        outcomes[0].executed
    };
    executed(ImportOptions::default());
    assert!(!executed(ImportOptions::default()));
    assert!(executed(ImportOptions { force: true }));
}

#[test]
fn changed_file_batch_streams_progress_and_publishes_once() {
    let (project, service) = fixture_project(&[
        ("first.txt", "first"),
        ("second.txt", "second"),
        ("query-only.txt", "query-only"),
    ]);
    let before_generations = published_generation_count(project.path());

    let (progress, completion, dependency_index) = run_batch(
        &service,
        ImportBatchCancellation::new(),
        &["assets/first.txt", "assets/second.txt"],
    );

    assert!(matches!(
        progress.first(),
        Some(ImportBatchProgress::Planning)
    ));
    assert!(progress.iter().any(|event| matches!(
        event,
        ImportBatchProgress::Planned { actions } if actions.len() == 2
    )));
    assert!(progress.iter().any(|event| matches!(
        event,
        ImportBatchProgress::ActionCompleted {
            completed: 2,
            total: 2,
            ..
        }
    )));
    assert!(matches!(
        progress.last(),
        Some(ImportBatchProgress::Published {
            completed: 2,
            total: 2,
            ..
        })
    ));
    assert!(
        dependency_index
            .expect("published batch refreshes dependency index")
            .is_ok()
    );
    let outcomes = match completion {
        ImportBatchCompletion::Published { outcomes, .. } => outcomes,
        ImportBatchCompletion::Cancelled => panic!("uncancelled batch must publish"),
    };
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.source_path.as_str())
            .collect::<Vec<_>>(),
        ["first.txt", "second.txt"]
    );
    assert_eq!(
        published_generation_count(project.path()),
        before_generations + 1
    );

    let store =
        acacia_asset::ProjectImportStore::open(project.path()).expect("open published generation");
    assert!(
        store
            .registry()
            .lookup_by_path("assets/first.txt")
            .is_some()
    );
    assert!(
        store
            .registry()
            .lookup_by_path("assets/second.txt")
            .is_some()
    );
    assert!(
        store
            .registry()
            .lookup_by_path("assets/query-only.txt")
            .is_none()
    );
}

#[test]
fn cancelled_changed_file_batch_does_not_publish() {
    let (project, service) = fixture_project(&[("cancelled.txt", "cancelled")]);
    let before_generations = published_generation_count(project.path());
    let cancellation = ImportBatchCancellation::new();
    cancellation.cancel();

    let (progress, completion, dependency_index) =
        run_batch(&service, cancellation, &["assets/cancelled.txt"]);

    assert_eq!(progress, vec![ImportBatchProgress::Planning]);
    assert_eq!(completion, ImportBatchCompletion::Cancelled);
    assert!(dependency_index.is_none());
    assert_eq!(
        published_generation_count(project.path()),
        before_generations
    );
    let store =
        acacia_asset::ProjectImportStore::open(project.path()).expect("open baseline generation");
    assert!(
        store
            .registry()
            .lookup_by_path("assets/cancelled.txt")
            .is_none()
    );
}
