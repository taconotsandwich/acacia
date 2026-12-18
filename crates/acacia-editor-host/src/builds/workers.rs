use std::path::PathBuf;
use std::thread::JoinHandle;

use super::PlatformBuilder;
use acacia_editor::project::{self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError};
use acacia_editor::session::EditorJobId;

pub(super) enum BuildScriptsCompletion {
    Success {
        job_id: EditorJobId,
        outcome: Box<BuildOutcome>,
    },
    Failure {
        job_id: EditorJobId,
        error: Box<EditorProjectError>,
    },
    Cancelled {
        job_id: EditorJobId,
    },
}

/// What a script build thread sends: each stage as it starts, then how the
/// build ended.
pub(super) enum BuildScriptsMessage {
    Stage { job_id: EditorJobId, stage: String },
    Done(BuildScriptsCompletion),
}

pub(super) enum NativePluginBuildCompletion {
    Success {
        job_id: EditorJobId,
        /// How many plugin dylibs the build produced, for the console line.
        plugins: usize,
    },
    Failure {
        job_id: EditorJobId,
        error: String,
    },
    Cancelled {
        job_id: EditorJobId,
    },
}

pub(super) enum PlatformBuildMessage {
    Started {
        job_id: EditorJobId,
    },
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
    tx: std::sync::mpsc::Sender<BuildScriptsMessage>,
    job_id: EditorJobId,
    params: BuildScriptsParams,
    cancel: BuildCancelHandle,
    builder: std::sync::Arc<dyn super::ScriptBuilder>,
    native_changed: bool,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let stage_tx = tx.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe({
            let cancel = cancel.clone();
            move || {
                builder
                    .run(&params, &cancel, native_changed, &mut |stage| {
                        let _ = stage_tx.send(BuildScriptsMessage::Stage {
                            job_id,
                            stage: stage.to_owned(),
                        });
                    })
                    .map_err(Box::new)
            }
        }));
        let completion = match result {
            Ok(Ok(outcome)) => BuildScriptsCompletion::Success {
                job_id,
                outcome: Box::new(outcome),
            },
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
        let _ = tx.send(BuildScriptsMessage::Done(completion));
    })
}

/// Compile the project's native plugin crates off the UI thread.
///
/// The manifest is loaded here rather than passed in so the whole "what does this
/// project declare, and does it build" question settles on one thread: the
/// manifest can change between the freshness probe and the build, and a stale copy
/// captured on the UI thread would compile the wrong set of crates.
pub(super) fn spawn_native_plugin_build_thread(
    tx: std::sync::mpsc::Sender<NativePluginBuildCompletion>,
    job_id: EditorJobId,
    project_dir: PathBuf,
    cancel: BuildCancelHandle,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let manifest = acacia_project::manifest::ProjectManifest::load(&project_dir)
                .map_err(|error| NativePluginBuildFailure::Message(error.to_string()))?;
            let mut artifacts = acacia_project::native_plugins::build_runtime_plugins(&project_dir, &manifest, &|| {
                cancel.is_cancelled()
            })
            .map_err(|error| match error {
                acacia_project::native_plugins::NativePluginError::BuildCancelled { .. } => {
                    NativePluginBuildFailure::Cancelled
                }
                error => NativePluginBuildFailure::Message(error.to_string()),
            })?;
            if let Some(image) =
                acacia_project::native_plugins::editor_image::build(&project_dir, &manifest, &|| cancel.is_cancelled())
                    .map_err(|error| {
                        if cancel.is_cancelled() {
                            NativePluginBuildFailure::Cancelled
                        } else {
                            NativePluginBuildFailure::Message(error.to_string())
                        }
                    })?
            {
                artifacts.push(image.library);
            }
            Ok::<_, NativePluginBuildFailure>(artifacts)
        }));
        let completion = match result {
            Ok(Ok(artifacts)) => NativePluginBuildCompletion::Success {
                job_id,
                plugins: artifacts.len(),
            },
            Ok(Err(NativePluginBuildFailure::Cancelled)) => NativePluginBuildCompletion::Cancelled { job_id },
            Ok(Err(NativePluginBuildFailure::Message(error))) => NativePluginBuildCompletion::Failure { job_id, error },
            Err(_) => NativePluginBuildCompletion::Failure {
                job_id,
                error: "the native plugin build thread panicked".to_string(),
            },
        };
        let _ = tx.send(completion);
    })
}

/// A cancellation kept distinct from an ordinary failure, so the drain can retire
/// the job as Cancelled rather than reporting the user's own Stop as an error.
enum NativePluginBuildFailure {
    Cancelled,
    Message(String),
}

pub(super) fn spawn_platform_build_thread(
    tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    job_id: EditorJobId,
    params: project::PlatformBuildParams,
    cancel: BuildCancelHandle,
    builder: std::sync::Arc<dyn PlatformBuilder>,
    imports: Option<crate::import_watcher::BuildImportHandoff>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let line_tx = tx.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(imports) = &imports {
                imports.wait(&cancel)?;
            }
            if cancel.is_cancelled() {
                return Err(project::PlatformBuildError::Cancelled);
            }
            let _ = tx.send(PlatformBuildMessage::Started { job_id });
            builder.run(&params, &cancel, &mut |line| {
                let _ = line_tx.send(PlatformBuildMessage::Line { job_id, line });
            })
        }));
        drop(imports);
        let result = result.unwrap_or(Err(project::PlatformBuildError::NonZeroExit { code: None }));
        let _ = tx.send(PlatformBuildMessage::Done { job_id, result });
    })
}
