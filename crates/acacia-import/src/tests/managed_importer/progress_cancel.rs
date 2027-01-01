//! End-to-end checks for C# importer progress reporting and cancellation.

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_asset::{
    ImportActionIdentity, ImportAnalyzeRequest, ImportExecuteRequest, ImportPrimaryInput, ImportProgressSink,
    ImportProgressUpdate, ImportTarget, ImporterActionIdentity, ImporterRequest, ImporterResponse, ImporterSettings,
    hash_file,
};
use acacia_core::AssetId;

use crate::pipeline::{
    ImportBatchCancellation, ImportBatchProgress, ImportBatchProgressReporter, ImportBatchRun, ImportOptions,
    ImportPipeline,
};
use crate::test_support::fixture_worker_path;
use crate::worker::{
    WorkerPoolConfig, WorkerSupervisor, test_importers::PACKAGE_SUPERVISOR_PROBE, worker_request_hooks,
};

use super::{ImporterFixture, Project, read_output, write};

const PROGRESS_CANCEL_IMPORTER_SOURCE: &str = r#"
using System;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Acacia.Editor.Assets;

namespace Fixture.Import;

[AssetImporter("acme.progress-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class ProgressCsvImporter : AssetImporter
{
    private static AssetImportContext? _capturedContext;

    protected override void Analyze(AssetImportAnalysisContext context)
    {
        var text = File.ReadAllText(context.SourcePath).Trim();
        if (!text.StartsWith("analyze-wait:", StringComparison.Ordinal))
        {
            return;
        }

        var dir = Path.GetDirectoryName(context.SourcePath)!;
        var entered = Path.Combine(dir, "analyze.entered");
        var release = Path.Combine(dir, "analyze.release");
        File.WriteAllText(entered, "entered");
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(15);
        while (!File.Exists(release))
        {
            if (DateTime.UtcNow >= deadline)
            {
                throw new TimeoutException("Timed out waiting for analyze.release marker.");
            }
            Thread.Sleep(5);
        }
    }

    protected override void Import(AssetImportContext context)
    {
        var raw = File.ReadAllText(context.SourcePath).Trim();
        var mode = raw.StartsWith("analyze-wait:", StringComparison.Ordinal)
            ? raw["analyze-wait:".Length..]
            : raw;
        switch (mode)
        {
            case "valid":
                context.ReportProgress("reading", 1, 3);
                context.ReportProgress("building", 2, null);
                context.ReportProgress("done", 3, 3);
                _capturedContext = context;
                context.SetMain("ok");
                return;

            case "check-not-cancelled":
                context.CancellationToken.ThrowIfCancellationRequested();
                context.SetMain("clean");
                return;

            case "after-return":
                var previous = _capturedContext
                    ?? throw new InvalidOperationException("No captured context from earlier import.");
                previous.ReportProgress("late", 1, 1);
                context.SetMain("unexpected");
                return;

            case "off-thread":
                Task.Run(() => context.ReportProgress("bg", 1, 2)).GetAwaiter().GetResult();
                context.SetMain("unexpected");
                return;

            case "bad-negative-completed":
                context.ReportProgress("bad", -1, 5);
                context.SetMain("unexpected");
                return;

            case "bad-negative-total":
                context.ReportProgress("bad", 0, -1);
                context.SetMain("unexpected");
                return;

            case "bad-exceeds-total":
                context.ReportProgress("bad", 5, 3);
                context.SetMain("unexpected");
                return;

            case "wait-cancel":
                var callbackThreadPool = false;
                var callbackFired = new ManualResetEventSlim(false);
                using (context.CancellationToken.Register(() =>
                {
                    callbackThreadPool = Thread.CurrentThread.IsThreadPoolThread;
                    callbackFired.Set();
                }))
                {
                    context.ReportProgress("waiting", 0, 1);
                    var signalled = context.CancellationToken.WaitHandle.WaitOne(TimeSpan.FromSeconds(20));
                    callbackFired.Wait(TimeSpan.FromSeconds(5));
                    var marker = Path.Combine(Path.GetDirectoryName(context.SourcePath)!, "cancel-marker.txt");
                    File.WriteAllText(marker, $"unblocked={signalled} callbackThreadPool={callbackThreadPool}");
                    context.CancellationToken.ThrowIfCancellationRequested();
                }
                context.SetMain("not-cancelled");
                return;

            case "throwing-cancel-callback":
                using (context.CancellationToken.Register(() =>
                    throw new InvalidOperationException("boom from cancel callback")))
                {
                    context.ReportProgress("waiting-throw", 0, 1);
                    context.CancellationToken.WaitHandle.WaitOne(TimeSpan.FromSeconds(20));
                    context.CancellationToken.ThrowIfCancellationRequested();
                }
                context.SetMain("not-cancelled");
                return;

            default:
                throw new InvalidOperationException($"Unknown test mode '{mode}'.");
        }
    }
}
"#;

#[test]
fn progress_updates_reach_pipeline_and_invalid_calls_throw() {
    let importer = ImporterFixture::build_source(1, PROGRESS_CANCEL_IMPORTER_SOURCE);
    let project = Project::new();
    let mut pipeline = project.pipeline(&importer);

    write(&project.source, "valid");
    let updates = Arc::new(Mutex::new(Vec::<(String, u64, Option<u64>)>::new()));
    let captured = Arc::clone(&updates);
    let cancellation = ImportBatchCancellation::new();
    let mut on_progress = |event: ImportBatchProgress| {
        if let ImportBatchProgress::ActionAdvanced { update, .. } = event {
            captured
                .lock()
                .expect("lock updates")
                .push((update.stage, update.completed, update.total));
        }
    };
    let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut on_progress);
    let run = pipeline
        .import_files_with_progress(
            std::slice::from_ref(&project.source),
            ImportOptions { force: true },
            &mut reporter,
        )
        .expect("valid progress import succeeds");
    let ImportBatchRun::Completed(outcomes) = run else {
        panic!("expected completed batch");
    };
    assert_eq!(outcomes.len(), 1);
    assert_eq!(read_output(&pipeline, outcomes[0].asset_id), "ok");
    assert_eq!(
        *updates.lock().expect("lock updates"),
        vec![
            ("reading".to_owned(), 1, Some(3)),
            ("building".to_owned(), 2, None),
            ("done".to_owned(), 3, Some(3)),
        ]
    );

    for (mode, expected_fragment) in [
        ("after-return", "after Import has returned"),
        ("off-thread", "thread running Import"),
        ("bad-negative-completed", "negative"),
        ("bad-negative-total", "negative"),
        ("bad-exceeds-total", "exceeds total"),
    ] {
        write(&project.source, mode);
        let failure = pipeline
            .import_file(&project.source)
            .expect_err(&format!("mode `{mode}` must fail"));
        assert!(
            failure
                .message()
                .to_lowercase()
                .contains(&expected_fragment.to_lowercase()),
            "mode `{mode}` message should mention `{expected_fragment}`: {failure}"
        );
    }

    pipeline.shutdown().expect("stop worker");
}

#[test]
fn cancellation_unblocks_wait_handle_and_reports_batch_cancelled() {
    let importer = ImporterFixture::build_source(1, PROGRESS_CANCEL_IMPORTER_SOURCE);
    let project = Project::new();
    let marker = project.root.join("assets/cancel-marker.txt");
    write(&project.source, "wait-cancel");

    let mut pipeline = project.pipeline(&importer);
    let cancellation = ImportBatchCancellation::new();
    let cancel_trigger = cancellation.clone();
    let mut on_progress = |event: ImportBatchProgress| {
        if let ImportBatchProgress::ActionAdvanced { update, .. } = event
            && update.stage == "waiting"
        {
            cancel_trigger.cancel();
        }
    };
    let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut on_progress);
    let run = pipeline
        .import_files_with_progress(
            std::slice::from_ref(&project.source),
            ImportOptions { force: true },
            &mut reporter,
        )
        .expect("cancelling a waiting managed importer must report Cancelled, not an error");
    assert!(
        matches!(run, ImportBatchRun::Cancelled),
        "expected ImportBatchRun::Cancelled"
    );
    assert!(
        Path::new(&marker).is_file(),
        "importer must unblock from CancellationToken.WaitHandle cleanly instead of being killed"
    );
    let marker_text = fs::read_to_string(&marker).expect("read cancel marker");
    assert_eq!(marker_text, "unblocked=True callbackThreadPool=True");

    pipeline.shutdown().expect("stop worker");
}

struct CancellationOnlySink {
    cancellation: ImportBatchCancellation,
}

impl ImportProgressSink for CancellationOnlySink {
    fn report(&mut self, _update: ImportProgressUpdate) {}

    fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }
}

fn wait_for_file(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !path.exists() {
        assert!(Instant::now() < deadline, "timed out waiting for {}", path.display());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn cancel_during_builtin_import_does_not_poison_next_managed_import() {
    let importer = ImporterFixture::build_source(1, PROGRESS_CANCEL_IMPORTER_SOURCE);
    let project = Project::new();
    let probe = project.root.join("assets/probe.supervisor");
    write(&probe, "cancel");
    write(&project.source, "check-not-cancelled");

    let registry = project.single_worker_registry(&importer, &[PACKAGE_SUPERVISOR_PROBE]);
    let mut pipeline = ImportPipeline::with_importer_registry(&project.root, registry, None);

    let cancellation = ImportBatchCancellation::new();
    let cancel_trigger = cancellation.clone();
    let entered = probe.with_extension("entered");
    let cancel_thread = std::thread::spawn(move || {
        wait_for_file(&entered);
        cancel_trigger.cancel();
    });

    let mut on_progress = |_event: ImportBatchProgress| {};
    let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut on_progress);
    let run = pipeline
        .import_files_with_progress(
            std::slice::from_ref(&probe),
            ImportOptions { force: true },
            &mut reporter,
        )
        .expect("cancelling built-in supervisor probe returns Cancelled");
    cancel_thread.join().expect("join cancel thread");
    assert!(
        matches!(run, ImportBatchRun::Cancelled),
        "expected ImportBatchRun::Cancelled for built-in probe"
    );
    assert!(probe.with_extension("cancelled").exists());
    assert_eq!(
        pipeline.worker_spawn_count(),
        1,
        "built-in probe cancellation must check the worker back in without respawning"
    );

    let outcome = pipeline
        .import_file(&project.source)
        .expect("subsequent managed import must not inherit cancelled state from built-in cancel");
    assert!(outcome.executed);
    assert_eq!(read_output(&pipeline, outcome.asset_id), "clean");
    assert_eq!(pipeline.worker_spawn_count(), 1);

    pipeline.shutdown().expect("stop worker");
}

#[test]
fn cancel_during_managed_analyze_does_not_poison_next_managed_import() {
    let importer = ImporterFixture::build_source(1, PROGRESS_CANCEL_IMPORTER_SOURCE);
    let project = Project::new();
    write(&project.source, "analyze-wait:check-not-cancelled");

    let initialization = project.initialization(&importer, &[]);
    let config = WorkerPoolConfig::new(
        NonZeroUsize::MIN,
        Duration::from_secs(30),
        Duration::from_secs(30),
        Duration::from_secs(60),
        Duration::from_secs(5),
    )
    .expect("single-worker config");
    let hooks = worker_request_hooks(&initialization);
    let (supervisor, catalog) = WorkerSupervisor::start(
        &fixture_worker_path(),
        &initialization,
        config,
        hooks,
        crate::ImportPreparationControl::default(),
    )
    .expect("start single-worker supervisor");
    let supervisor = Arc::new(supervisor);
    let entry = catalog
        .importers()
        .iter()
        .find(|entry| entry.metadata().id == "acme.progress-csv")
        .expect("managed importer entry");

    let asset_id = AssetId::new();
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        project.source_key(),
        project.source.to_string_lossy().into_owned(),
        project.root.join("assets").to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(project.source_key(), asset_id)]),
    )
    .expect("analyze request");
    let analyze_supervisor = Arc::clone(&supervisor);
    let cancellation = ImportBatchCancellation::new();
    let worker_cancellation = cancellation.clone();
    let analyze_thread = std::thread::spawn(move || {
        analyze_supervisor.invoke(
            "acme.progress-csv",
            ImporterRequest::Analyze(analyze_request),
            &mut CancellationOnlySink {
                cancellation: worker_cancellation,
            },
        )
    });

    let entered = project.root.join("assets/analyze.entered");
    let release = project.root.join("assets/analyze.release");
    wait_for_file(&entered);
    cancellation.cancel();
    // Wait past the 10 ms cancellation poll interval so the Cancel frame reaches
    // the worker's coordinator-input thread while Analyze is still running.
    std::thread::sleep(Duration::from_millis(150));
    write(&release, "go");

    let analyzed = analyze_thread
        .join()
        .expect("join analyze thread")
        .expect("Analyze finishes cleanly and returns worker to pool");
    let ImporterResponse::Analyzed(analysis) = analyzed else {
        panic!("expected ImporterResponse::Analyzed");
    };
    assert_eq!(supervisor.spawn_count(), 1);

    let output_dir = tempfile::tempdir().expect("temp output dir");
    let primary = ImportPrimaryInput::new(
        asset_id,
        project.source_key(),
        hash_file(&project.source).expect("hash source"),
    )
    .expect("primary input");
    let importer_identity = ImporterActionIdentity::new(
        entry.metadata().id.clone(),
        entry.metadata().algorithm_version.clone(),
        analysis.action_variant().to_owned(),
        entry.metadata().package.clone(),
        entry.engine_identity().to_owned(),
        entry.implementation().clone(),
    )
    .expect("importer identity");
    let action_identity = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        importer_identity,
    )
    .expect("action identity");
    let execute_request = ImportExecuteRequest::new(
        action_identity,
        project.source.to_string_lossy().into_owned(),
        output_dir.path().to_string_lossy().into_owned(),
        project.root.join("assets").to_string_lossy().into_owned(),
    )
    .expect("execute request");
    let executed = supervisor
        .invoke("acme.progress-csv", ImporterRequest::Execute(execute_request), &mut ())
        .expect("managed Import after cancelled Analyze must succeed");
    let ImporterResponse::Executed(result) = executed else {
        panic!("expected ImporterResponse::Executed");
    };
    let output_text = fs::read_to_string(&result.outputs[0].output_path).expect("read output");
    assert_eq!(output_text, "clean");
    assert_eq!(supervisor.spawn_count(), 1);

    supervisor.shutdown().expect("stop supervisor");
}

#[test]
fn throwing_cancel_callback_does_not_terminate_worker() {
    let importer = ImporterFixture::build_source(1, PROGRESS_CANCEL_IMPORTER_SOURCE);
    let project = Project::new();
    write(&project.source, "throwing-cancel-callback");

    let registry = project.single_worker_registry(&importer, &[]);
    let mut pipeline = ImportPipeline::with_importer_registry(&project.root, registry, None);

    let cancellation = ImportBatchCancellation::new();
    let cancel_trigger = cancellation.clone();
    let mut on_progress = |event: ImportBatchProgress| {
        if let ImportBatchProgress::ActionAdvanced { update, .. } = event
            && update.stage == "waiting-throw"
        {
            cancel_trigger.cancel();
        }
    };
    let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut on_progress);
    let run = pipeline
        .import_files_with_progress(
            std::slice::from_ref(&project.source),
            ImportOptions { force: true },
            &mut reporter,
        )
        .expect("throwing cancel callback must still report batch Cancelled, not lost worker");
    assert!(
        matches!(run, ImportBatchRun::Cancelled),
        "expected ImportBatchRun::Cancelled"
    );
    assert_eq!(pipeline.worker_spawn_count(), 1);

    write(&project.source, "check-not-cancelled");
    let outcome = pipeline
        .import_file(&project.source)
        .expect("same worker must serve subsequent import after throwing cancel callback");
    assert!(outcome.executed);
    assert_eq!(read_output(&pipeline, outcome.asset_id), "clean");
    assert_eq!(pipeline.worker_spawn_count(), 1);

    pipeline.shutdown().expect("stop worker");
}
