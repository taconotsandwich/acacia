//! End-to-end checks for C# importer progress reporting and cancellation.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::pipeline::{
    ImportBatchCancellation, ImportBatchProgress, ImportBatchProgressReporter, ImportBatchRun, ImportOptions,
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

    public override void Import(AssetImportContext context)
    {
        var mode = File.ReadAllText(context.SourcePath).Trim();
        switch (mode)
        {
            case "valid":
                context.ReportProgress("reading", 1, 3);
                context.ReportProgress("building", 2, null);
                context.ReportProgress("done", 3, 3);
                _capturedContext = context;
                context.SetMain("ok");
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
