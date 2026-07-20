use std::thread::JoinHandle;

use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError,
};
use acacia_editor::session::EditorJobId;

pub(super) enum BuildScriptsCompletion {
    Success {
        job_id: EditorJobId,
        outcome: BuildOutcome,
    },
    Failure {
        job_id: EditorJobId,
        error: Box<EditorProjectError>,
    },
    Cancelled {
        job_id: EditorJobId,
    },
}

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

pub(super) fn spawn_build_scripts_thread(
    tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    job_id: EditorJobId,
    params: BuildScriptsParams,
    cancel: BuildCancelHandle,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind({
            let cancel = cancel.clone();
            move || project::run_build_scripts_blocking(&params, &cancel).map_err(Box::new)
        });
        let completion = match result {
            Ok(Ok(outcome)) => BuildScriptsCompletion::Success { job_id, outcome },
            Ok(Err(error)) if matches!(error.as_ref(), EditorProjectError::BuildCancelled) => {
                BuildScriptsCompletion::Cancelled { job_id }
            }
            Ok(Err(error)) => BuildScriptsCompletion::Failure { job_id, error },
            Err(_) => BuildScriptsCompletion::Failure {
                job_id,
                error: Box::new(EditorProjectError::DotnetBuildFailed(
                    "the script build thread panicked".to_string(),
                )),
            },
        };
        let _ = tx.send(completion);
    })
}

pub(super) fn spawn_platform_build_thread(
    tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    job_id: EditorJobId,
    params: project::PlatformBuildParams,
    cancel: BuildCancelHandle,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let line_tx = tx.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            project::run_platform_build_blocking(&params, &cancel, |line| {
                let _ = line_tx.send(PlatformBuildMessage::Line { job_id, line });
            })
        }));
        let result = result.unwrap_or(Err(project::PlatformBuildError::Failed { code: None }));
        let _ = tx.send(PlatformBuildMessage::Done { job_id, result });
    })
}
