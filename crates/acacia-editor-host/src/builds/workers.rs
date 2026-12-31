use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use super::{BuildRoles, RouteRunner, ScriptBuilder};
use acacia_asset::RuntimeRole;
use acacia_editor::project::{
    BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError, RouteWorker, RouteWorkerError,
    ScriptBuildProgress,
};
use acacia_editor::session::EditorJobId;
use acacia_editor_protocol::jobs::JobId;
use serde_json::Value;

/// What a script build made for each role it finished.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct BuiltScripts {
    pub(super) client: Option<BuildOutcome>,
    pub(super) server: Option<BuildOutcome>,
}

pub(super) struct BuildScriptsCompletion {
    pub(super) job_id: EditorJobId,
    pub(super) built: BuiltScripts,
    /// Why the build ended before every role was built.
    pub(super) failure: Option<Box<EditorProjectError>>,
}

/// What a script build thread sends: each stage as it starts and each warning
/// as the build meets it, then how the build ended.
pub(super) enum BuildScriptsMessage {
    Stage { job_id: EditorJobId, stage: String },
    Warning { job_id: EditorJobId, warning: String },
    Done(Box<BuildScriptsCompletion>),
}

pub(super) struct NativePluginBuildCompletion {
    pub(super) job_id: EditorJobId,
    /// Whether the client's plugins and the editor's were built.
    pub(super) client_built: bool,
    /// How many plugin dylibs the build produced, for the console line.
    pub(super) result: Result<usize, NativePluginBuildFailure>,
}

pub(super) enum RouteMessage {
    Started {
        job_id: EditorJobId,
    },
    Line {
        job_id: EditorJobId,
        line: String,
    },
    Done {
        job_id: EditorJobId,
        result: Result<Value, RouteWorkerError>,
    },
}

pub(super) fn spawn_build_scripts_thread(
    tx: std::sync::mpsc::Sender<BuildScriptsMessage>,
    job_id: EditorJobId,
    builds: Vec<BuildScriptsParams>,
    cancel: BuildCancelHandle,
    builder: std::sync::Arc<dyn ScriptBuilder>,
    native_changed: bool,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut built = BuiltScripts::default();
        let mut failure = None;
        for params in &builds {
            let mut on_progress = |progress: ScriptBuildProgress<'_>| {
                let message = match progress {
                    ScriptBuildProgress::Stage(stage) => BuildScriptsMessage::Stage {
                        job_id,
                        stage: match params.role {
                            _ if builds.len() == 1 => stage.to_owned(),
                            RuntimeRole::Client => format!("Client: {stage}"),
                            RuntimeRole::Server => format!("Server: {stage}"),
                        },
                    },
                    ScriptBuildProgress::Warning(warning) => BuildScriptsMessage::Warning {
                        job_id,
                        warning: warning.to_owned(),
                    },
                };
                let _ = tx.send(message);
            };
            match build_role(builder.as_ref(), params, &cancel, native_changed, &mut on_progress) {
                Ok(outcome) => match params.role {
                    RuntimeRole::Client => built.client = Some(outcome),
                    RuntimeRole::Server => built.server = Some(outcome),
                },
                Err(error) => {
                    failure = Some(Box::new(error));
                    break;
                }
            }
        }
        let _ = tx.send(BuildScriptsMessage::Done(Box::new(BuildScriptsCompletion {
            job_id,
            built,
            failure,
        })));
    })
}

/// Build the scripts of one role.
fn build_role(
    builder: &dyn ScriptBuilder,
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
    native_changed: bool,
    on_progress: &mut dyn FnMut(ScriptBuildProgress<'_>),
) -> Result<BuildOutcome, EditorProjectError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        builder.run(params, cancel, native_changed, on_progress)
    }))
    .unwrap_or_else(|_| {
        let error = EditorProjectError::DotnetBuildFailed("the script build thread panicked".to_string());
        Err(failure_of(params.role, error))
    })
}

/// `error` as what failed the build of `role`: a server's names the server.
pub(super) fn failure_of(role: RuntimeRole, error: EditorProjectError) -> EditorProjectError {
    match role {
        RuntimeRole::Client => error,
        RuntimeRole::Server => EditorProjectError::ServerBuildFailed(Box::new(error)),
    }
}

/// Compile the project's native plugin crates off the UI thread, for each of
/// `roles` in turn; the client's half also builds the plugins the editor loads.
///
/// The manifest is loaded here rather than passed in so the whole "what does this
/// project declare, and does it build" question settles on one thread: the
/// manifest can change between the freshness probe and the build, and a stale copy
/// captured on the UI thread would compile the wrong set of crates.
pub(super) fn spawn_native_plugin_build_thread(
    tx: std::sync::mpsc::Sender<NativePluginBuildCompletion>,
    job_id: EditorJobId,
    project_dir: PathBuf,
    roles: BuildRoles,
    cancel: BuildCancelHandle,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut client_built = false;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let manifest = acacia_project::manifest::ProjectManifest::load(&project_dir)
                .map_err(|error| NativePluginBuildFailure::Message(error.to_string()))?;
            let mut plugins = 0;
            for role in roles.iter() {
                plugins += build_role_plugins(&project_dir, &manifest, role, &cancel)?;
                client_built |= role == RuntimeRole::Client;
            }
            Ok(plugins)
        }))
        .unwrap_or_else(|_| {
            Err(NativePluginBuildFailure::Message(
                "the native plugin build thread panicked".to_string(),
            ))
        });
        let _ = tx.send(NativePluginBuildCompletion {
            job_id,
            client_built,
            result,
        });
    })
}

/// Build the native plugins of one role, answering how many libraries that made.
fn build_role_plugins(
    project_dir: &Path,
    manifest: &acacia_project::manifest::ProjectManifest,
    role: RuntimeRole,
    cancel: &BuildCancelHandle,
) -> Result<usize, NativePluginBuildFailure> {
    let is_cancelled = || cancel.is_cancelled();
    let artifacts = acacia_project::native_plugins::build_runtime_plugins(project_dir, manifest, role, &is_cancelled)
        .map_err(|error| match (error, role) {
        (acacia_project::native_plugins::NativePluginError::BuildCancelled { .. }, _) => {
            NativePluginBuildFailure::Cancelled
        }
        (error, RuntimeRole::Client) => NativePluginBuildFailure::Message(error.to_string()),
        (error, RuntimeRole::Server) => NativePluginBuildFailure::Message(format!("the server build failed: {error}")),
    })?;
    Ok(artifacts.len())
}

/// A cancellation kept distinct from an ordinary failure, so the drain can retire
/// the job as Cancelled rather than reporting the user's own Stop as an error.
pub(super) enum NativePluginBuildFailure {
    Cancelled,
    Message(String),
}

/// Do `worker`'s route off the UI thread, once the imports under way are over.
pub(super) fn spawn_route_thread(
    tx: std::sync::mpsc::Sender<RouteMessage>,
    job_id: EditorJobId,
    worker: RouteWorker,
    run: Receiver<JobId>,
    cancel: BuildCancelHandle,
    runner: std::sync::Arc<dyn RouteRunner>,
    imports: Option<crate::import_watcher::BuildImportHandoff>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let line_tx = tx.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(imports) = &imports {
                imports.wait(&cancel)?;
            }
            if cancel.is_cancelled() {
                return Err(RouteWorkerError::Cancelled);
            }
            let _ = tx.send(RouteMessage::Started { job_id });
            runner.run(&worker, &run, &cancel, &mut |line| {
                let _ = line_tx.send(RouteMessage::Line { job_id, line });
            })
        }));
        drop(imports);
        let result = result.unwrap_or_else(|_| {
            Err(RouteWorkerError::RouteFailed {
                message: format!("The thread running {} panicked.", worker.api),
                value: None,
            })
        });
        let _ = tx.send(RouteMessage::Done { job_id, result });
    })
}
