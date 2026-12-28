//! The Project and Launcher routes this process serves. A command runs a route in
//! the foreground, here or where the [`router`] sends it. A Project route that
//! runs here leaves the record of its job in the project it acts on, where an
//! editor or an agent reads it as it reads any other job. In a worker of an
//! editor that holds the project, the record is the one the editor made for the
//! work.

use std::{
    io::{self, BufRead, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use acacia_editor_protocol::{
    agentic::{MAX_RUN_MAX_BYTES, RunArguments},
    jobs::{Job, JobId, JobStatus, JobStore, output},
    routes::{RouteSpec, api, route_specs},
};
use acacia_launcher::store::LauncherStore;
use acacia_scripting_tools::RouteScope;
use serde_json::Value;

#[cfg(feature = "lighting")]
use crate::bake_lighting;
#[cfg(feature = "build")]
use crate::build;
#[cfg(feature = "import")]
use crate::import;
#[cfg(feature = "test")]
use crate::project_test;
#[cfg(feature = "run")]
use crate::run;
#[cfg(feature = "editor")]
use crate::scripts;
use crate::{check, doctor, engine_packages, error::CliError, pkg, router};
use hosted_run::HostedRun;

pub(crate) mod hosted_run;
mod job_record;

struct HostedRoute {
    api: &'static str,
    run: fn(&RouteCall) -> Result<RouteReport, CliError>,
}

/// Every Project route this process serves, one entry each.
static ROUTES: &[HostedRoute] = &[
    HostedRoute {
        api: api::PROJECT_JOBS_READ_ARTIFACT,
        run: read_artifact,
    },
    HostedRoute {
        api: api::PROJECT_CHECK,
        run: check::run,
    },
    HostedRoute {
        api: api::PROJECT_DOCTOR,
        run: doctor::run,
    },
    HostedRoute {
        api: api::PROJECT_ENGINE_PACKAGES_LIST,
        run: engine_packages::run_list,
    },
    HostedRoute {
        api: api::PROJECT_ENGINE_PACKAGES_SET_ENABLED,
        run: engine_packages::run_set_enabled,
    },
    HostedRoute {
        api: api::PROJECT_RENAME,
        run: crate::rename::run_rename,
    },
    #[cfg(feature = "build")]
    HostedRoute {
        api: api::PROJECT_BUILD,
        run: build::run_build,
    },
    #[cfg(feature = "build")]
    HostedRoute {
        api: api::PROJECT_CLEAN,
        run: build::run_clean,
    },
    #[cfg(feature = "run")]
    HostedRoute {
        api: api::PROJECT_RUN,
        run: run::run,
    },
    #[cfg(feature = "test")]
    HostedRoute {
        api: api::PROJECT_TEST_LIST,
        run: project_test::run_list,
    },
    #[cfg(feature = "test")]
    HostedRoute {
        api: api::PROJECT_TEST_RUN,
        run: project_test::run_run,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_INSTALL,
        run: pkg::run_install,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_ADD,
        run: pkg::run_add,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_REMOVE,
        run: pkg::run_remove,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_UPDATE,
        run: pkg::run_update,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_LIST,
        run: pkg::run_list,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_OVERRIDE_PATH,
        run: pkg::run_override_path,
    },
    HostedRoute {
        api: api::PROJECT_PACKAGES_PUBLISH,
        run: pkg::run_publish,
    },
    #[cfg(feature = "import")]
    HostedRoute {
        api: api::PROJECT_IMPORT,
        run: import::run,
    },
    #[cfg(feature = "editor")]
    HostedRoute {
        api: api::PROJECT_SCRIPTS_CREATE,
        run: scripts::run_create,
    },
    #[cfg(feature = "editor")]
    HostedRoute {
        api: api::PROJECT_SCRIPTS_BUILD,
        run: scripts::run_build,
    },
    #[cfg(feature = "lighting")]
    HostedRoute {
        api: api::PROJECT_LIGHTING_BAKE,
        run: bake_lighting::run,
    },
];

/// Load the route registry, with the authoring routes of the engine packages when
/// the editor is in this build. Nothing finds a route before that.
pub(crate) fn load_registry() {
    #[cfg(feature = "editor")]
    acacia_editor_cli::initialize_editor_registry();
    #[cfg(not(feature = "editor"))]
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

/// Every route a run in this process or in the launcher app can reach.
pub(crate) fn served() -> impl Iterator<Item = &'static RouteSpec> {
    route_specs().filter(|spec| spec.scope == RouteScope::Launcher || ROUTES.iter().any(|route| route.api == spec.api))
}

/// One call of a route, its arguments of the types the route's spec declares.
pub struct RouteCall<'a> {
    /// The project the route acts on, when it is called on one.
    pub project: Option<&'a Path>,
    pub arguments: Value,
    /// Set once the work is to stop.
    pub cancellation: Arc<AtomicBool>,
}

impl RouteCall<'_> {
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.load(Ordering::Acquire)
    }

    /// Fail with `Cancelled` once the work is to stop.
    pub fn ensure_running(&self) -> Result<(), CliError> {
        if self.is_cancelled() {
            Err(CliError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// The project of a route that acts on nothing else.
    pub fn required_project(&self) -> Result<&Path, CliError> {
        self.project.ok_or(CliError::ProjectRequired)
    }
}

/// What a route's work came to. Work that ran to its end has a value even when
/// it failed: the report of a check names the errors it failed with.
pub struct RouteReport {
    pub value: Value,
    pub failure: Option<CliError>,
}

/// How a call of a route ended.
#[derive(Debug)]
pub struct RouteReply {
    /// The job whose record the project keeps, when the route was called on one.
    pub job_id: Option<JobId>,
    pub value: Option<Value>,
    pub error: Option<CliError>,
    /// Another process ran the route, so nothing it printed as it went was seen here.
    pub elsewhere: bool,
}

impl RouteReply {
    /// How a call ended whose `job` another process ran.
    fn of_job_elsewhere(job: Job) -> Self {
        let mut result = output::with_images(job.result.unwrap_or_default());
        let steps = result["results"].as_array();
        let error = match job.status {
            JobStatus::Succeeded if result["truncated"] == true => Some(CliError::ResultLost {
                job: job.job_id.clone(),
            }),
            JobStatus::Succeeded => None,
            JobStatus::Cancelled => Some(CliError::Cancelled),
            _ => {
                let last = steps.map_or(Some(&result), |steps| steps.last());
                let message = last.and_then(|last| last["error"]["message"].as_str());
                Some(CliError::RouteFailed {
                    message: message.unwrap_or(&job.message).to_owned(),
                })
            }
        };
        Self {
            job_id: Some(job.job_id),
            value: match steps {
                Some(_) => Some(result),
                None => result.get_mut("value").map(Value::take),
            },
            error,
            elsewhere: true,
        }
    }

    /// End a command with this reply: `print` its value, then fail as it failed.
    pub fn finish(self, print: impl FnOnce(Value) -> Result<(), CliError>) -> Result<(), CliError> {
        if let Some(value) = self.value {
            print(value)?;
        }
        self.error.map_or(Ok(()), Err)
    }
}

/// The editor's job this process does, when it is a worker.
static WORKER_JOB: OnceLock<JobId> = OnceLock::new();

/// Make this process a worker: its routes run here although an editor holds the
/// project, and their outcome goes in the record of `job`, which that editor made.
pub fn work_for(job: JobId) {
    WORKER_JOB.get_or_init(|| job);
}

/// Run a route to its end where it belongs. Ctrl-C cancels it there.
pub fn run_in_foreground(api: &str, project: Option<&Path>, arguments: Value) -> Result<RouteReply, CliError> {
    run_in_foreground_with(api, project, arguments.clone(), arguments)
}

/// [`run_in_foreground`] of a call with arguments that mean something in this
/// process only, such as a path from its working directory. A process elsewhere
/// is sent `elsewhere` in place of `arguments`.
pub fn run_in_foreground_with(
    api: &str,
    project: Option<&Path>,
    arguments: Value,
    elsewhere: Value,
) -> Result<RouteReply, CliError> {
    run_all_in_foreground(project, None, &call_of(api, arguments), call_of(api, elsewhere))
}

/// Do `run` to its end where it belongs, which is told of it as `elsewhere`
/// unless that is this process. Ctrl-C cancels it there. Launcher routes act on
/// `launcher`.
pub(crate) fn run_all_in_foreground(
    project: Option<&Path>,
    launcher: Option<&LauncherStore>,
    run: &RunArguments,
    elsewhere: RunArguments,
) -> Result<RouteReply, CliError> {
    let cancellation = interruption()?;
    let worker_job = WORKER_JOB.get();
    if worker_job.is_none() {
        let elsewhere = RunArguments {
            max_bytes: Some(MAX_RUN_MAX_BYTES),
            ..elsewhere
        };
        if let Some(job) = router::run_elsewhere(project, &elsewhere, &cancellation)? {
            return Ok(RouteReply::of_job_elsewhere(job));
        }
    }
    run_here(HostedRun::of(run, launcher)?, project, &cancellation, worker_job)
}

/// Do `run` in this process, as the work of `worker_job` or as a job of its own.
fn run_here(
    run: HostedRun,
    project: Option<&Path>,
    cancellation: &Arc<AtomicBool>,
    worker_job: Option<&JobId>,
) -> Result<RouteReply, CliError> {
    let record = run.record(project, worker_job)?;
    Ok(run.run(project, cancellation, record))
}

/// `path`, typed for the working directory of this process, for a worker of the
/// editor that has `project` open: it works in the project folder.
pub(crate) fn path_for_worker(project: &Path, path: &Path) -> std::io::Result<PathBuf> {
    if std::env::current_dir()?.canonicalize()? == project.canonicalize()? {
        Ok(path.to_owned())
    } else {
        std::path::absolute(path)
    }
}

/// Run a route here for the process that holds the other end of standard input.
/// The first line there is the route's arguments, and the end of it cancels the
/// work, so the work never outlives that process.
pub fn run_for_parent(api: &str, project: &Path) -> Result<(), CliError> {
    let mut arguments = String::new();
    io::stdin().lock().read_line(&mut arguments)?;
    let arguments = serde_json::from_str(&arguments)?;
    cancel_with_parent()?;
    run(api, Some(project), arguments, interruption()?, WORKER_JOB.get())?.finish(|_| Ok(()))
}

/// Cancel the work of this process, as Ctrl-C does, once the process that holds
/// the other end of standard input closes it or dies.
pub fn cancel_with_parent() -> Result<(), CliError> {
    cancel_at_end_of(io::stdin(), interruption()?)
}

/// Set `cancelled` once `input` ends, which its writer holds open for as long as
/// it wants the work of this process.
fn cancel_at_end_of(mut input: impl Read + Send + 'static, cancelled: Arc<AtomicBool>) -> Result<(), CliError> {
    // The writer may outlive the work, so nothing joins this thread.
    std::thread::Builder::new()
        .name("acacia-parent-lifetime".into())
        .spawn(move || {
            let _ = io::copy(&mut input, &mut io::sink());
            cancelled.store(true, Ordering::Release);
        })
        .map(|_| ())
        .map_err(|source| CliError::ParentLifetimeWatchSpawn { source })
}

/// The flag Ctrl-C sets, for all the work of this process: a process takes one
/// handler. Work that does not heed the first Ctrl-C ends with the process at
/// the second.
pub(crate) fn interruption() -> Result<Arc<AtomicBool>, CliError> {
    static INTERRUPTED: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    let mut interrupted = INTERRUPTED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(flag) = &*interrupted {
        return Ok(Arc::clone(flag));
    }
    let flag = Arc::new(AtomicBool::new(false));
    let handler = Arc::clone(&flag);
    ctrlc::set_handler(move || {
        if handler.swap(true, Ordering::AcqRel) {
            std::process::exit(CliError::Cancelled.exit_code().into());
        }
    })
    .map_err(|source| CliError::InterruptHandler { source })?;
    Ok(Arc::clone(interrupted.insert(flag)))
}

/// Run a Project route in this process until it ends, or until it heeds
/// `cancellation`, as the work of `worker_job` or as a job of its own. A call
/// the route's spec refuses fails here and leaves no job.
pub fn run(
    api: &str,
    project: Option<&Path>,
    arguments: Value,
    cancellation: Arc<AtomicBool>,
    worker_job: Option<&JobId>,
) -> Result<RouteReply, CliError> {
    run_here(
        HostedRun::of(&call_of(api, arguments), None)?,
        project,
        &cancellation,
        worker_job,
    )
}

fn call_of(api: &str, arguments: Value) -> RunArguments {
    RunArguments {
        operation: Some(api.to_owned()),
        args: Some(arguments),
        ..Default::default()
    }
}

/// One page of a result too large to hand back whole.
fn read_artifact(call: &RouteCall) -> Result<RouteReport, CliError> {
    Ok(RouteReport {
        value: JobStore::read_artifact(call.project, call.arguments.clone())?,
        failure: None,
    })
}

#[cfg(test)]
#[path = "tests/routes/mod.rs"]
mod tests;
