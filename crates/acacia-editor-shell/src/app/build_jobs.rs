use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError,
};
use acacia_editor::service::EditorJobId;

/// Outcome of a background Build Scripts job, sent from the build thread back to
/// the UI thread over an `mpsc` channel and drained by the viewport timer. All
/// fields are `Send` (the editor types involved carry no `Rc`/raw pointers), so
/// the closure that produces this can run off-thread; the timer applies it via
/// `EditorService::apply_script_build_result` and resolves the job.
pub(super) enum BuildScriptsCompletion {
    Success {
        job_id: EditorJobId,
        outcome: BuildOutcome,
    },
    Failure {
        job_id: EditorJobId,
        error: EditorProjectError,
    },
    /// The build was cancelled (the user clicked Cancel in the Tasks panel and
    /// the live `dotnet` process was killed). The job has *already* been flipped
    /// to `Cancelled` on the UI thread by the cancel handler, so the timer drain
    /// only needs to log + clear the building flag -- it must NOT apply a result
    /// over the already-terminal job. See the drain's race guard.
    Cancelled { job_id: EditorJobId },
}

/// A streamed output line, or the terminal result, of a background platform build
/// (File > Build...). Sent from the build thread and drained by the viewport timer:
/// each `Line` is appended to the Console as it arrives; `Done` resolves the Tasks
/// job. Separate from [`BuildScriptsCompletion`](BuildScriptsCompletion) so the
/// two build paths stay isolated.
pub(super) enum PlatformBuildMessage {
    Line {
        job_id: EditorJobId,
        line: String,
    },
    Done {
        job_id: EditorJobId,
        result: Result<project::PlatformBuildSummary, project::PlatformBuildError>,
    },
}

/// Run the blocking script build on a detached thread and report the result back
/// over `tx`. The blocking call is wrapped in `catch_unwind` so a panicking build
/// (e.g. a `dotnet` integration that aborts) still produces a `Failure` completion
/// rather than leaving the job stuck `Running` forever. The send is best-effort:
/// if the receiver (the viewport timer) is gone the editor is shutting down.
pub(super) fn spawn_build_scripts_thread(
    tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    job_id: EditorJobId,
    params: BuildScriptsParams,
    cancel: BuildCancelHandle,
) {
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind({
            let cancel = cancel.clone();
            move || project::run_build_scripts_blocking(&params, &cancel)
        });
        let completion = match result {
            Ok(Ok(outcome)) => BuildScriptsCompletion::Success { job_id, outcome },
            // A cancelled build is distinct from a real failure: the worker
            // returns `BuildCancelled` when the handle was tripped. Map it to the
            // Cancelled completion so the drain leaves the (already-Cancelled) job
            // alone instead of failing it.
            Ok(Err(EditorProjectError::BuildCancelled)) => {
                BuildScriptsCompletion::Cancelled { job_id }
            }
            Ok(Err(error)) => BuildScriptsCompletion::Failure { job_id, error },
            Err(_) => BuildScriptsCompletion::Failure {
                job_id,
                error: EditorProjectError::DotnetBuildFailed(
                    "the script build thread panicked".to_string(),
                ),
            },
        };
        let _ = tx.send(completion);
    });
}

/// Run a platform build (`acacia build` / `acacia run`) on a detached thread,
/// streaming each output line back over `tx` and reporting the terminal result.
/// Mirrors [`spawn_build_scripts_thread`]; the blocking call is wrapped in
/// `catch_unwind` so a panicking build still resolves the job rather than leaving
/// it stuck `Running`.
pub(super) fn spawn_platform_build_thread(
    tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    job_id: EditorJobId,
    params: project::PlatformBuildParams,
    cancel: BuildCancelHandle,
) {
    std::thread::spawn(move || {
        let line_tx = tx.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            project::run_platform_build_blocking(&params, &cancel, |line| {
                let _ = line_tx.send(PlatformBuildMessage::Line { job_id, line });
            })
        }));
        let result = match result {
            Ok(result) => result,
            Err(_) => Err(project::PlatformBuildError::Failed { code: None }),
        };
        let _ = tx.send(PlatformBuildMessage::Done { job_id, result });
    });
}
