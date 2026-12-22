//! The Project routes this process serves. A route runs here in the foreground,
//! and leaves the record of its job in the project it acts on, where an editor
//! or an agent reads it as it reads any other job.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use acacia_editor_protocol::{
    agentic::{self, DEFAULT_RUN_MAX_BYTES},
    jobs::{Job, JobId, JobStatus, JobStore, duration_ms, new_session_id, output},
    routes::{api, route_spec, validate_argument_types},
    startup::unix_now_ms,
};
use serde_json::{Value, json};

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
use crate::{check, doctor, engine_packages, error::CliError, pkg};

struct HostedRoute {
    api: &'static str,
    run: fn(&RouteCall) -> Result<RouteReport, CliError>,
}

/// Every route this process serves, one entry each.
static ROUTES: &[HostedRoute] = &[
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
        api: api::PROJECT_PACKAGES_NEW,
        run: pkg::run_new,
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
        api: api::PROJECT_SCRIPTS_BUILD,
        run: scripts::run,
    },
    #[cfg(feature = "lighting")]
    HostedRoute {
        api: api::PROJECT_LIGHTING_BAKE,
        run: bake_lighting::run,
    },
];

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
}

impl RouteReply {
    /// End a command with this reply: `print` its value, then fail as it failed.
    pub fn finish(self, print: impl FnOnce(Value) -> Result<(), CliError>) -> Result<(), CliError> {
        if let Some(value) = self.value {
            print(value)?;
        }
        self.error.map_or(Ok(()), Err)
    }
}

/// Run a route as this process's own work, which Ctrl-C cancels.
pub fn run_in_foreground(api: &str, project: Option<&Path>, arguments: Value) -> Result<RouteReply, CliError> {
    run(api, project, arguments, interruption()?)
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

/// Run a route until it ends, or until it heeds `cancellation`. A call the
/// route's spec refuses fails here and leaves no job.
pub fn run(
    api: &str,
    project: Option<&Path>,
    arguments: Value,
    cancellation: Arc<AtomicBool>,
) -> Result<RouteReply, CliError> {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let (Some(route), Some(spec)) = (ROUTES.iter().find(|route| route.api == api), route_spec(api)) else {
        return Err(CliError::RouteNotServed { api: api.into() });
    };
    validate_argument_types(spec, &agentic::request(api, arguments.clone())?.arguments)?;

    let record = project.and_then(|project| JobRecord::start(project, api));
    let call = RouteCall {
        project,
        arguments,
        cancellation,
    };
    let outcome = (route.run)(&call);
    let cancelled = call.is_cancelled();
    let (status, result) = match &outcome {
        Ok(RouteReport { value, failure: None }) => (JobStatus::Succeeded, json!({"value":value})),
        Ok(RouteReport {
            value,
            failure: Some(error),
        }) if matches!(error, CliError::Cancelled) => (
            JobStatus::Cancelled,
            json!({"value":value,"error":{"code":"cancelled","message":error.to_string()}}),
        ),
        Ok(RouteReport {
            value,
            failure: Some(error),
        }) => (
            JobStatus::Failed,
            json!({"value":value,"error":{"code":"failed","message":error.to_string()}}),
        ),
        Err(error) if cancelled => (
            JobStatus::Cancelled,
            json!({"error":{"code":"cancelled","message":error.to_string()}}),
        ),
        Err(error) => (
            JobStatus::Failed,
            json!({"error":{"code":"failed","message":error.to_string()}}),
        ),
    };
    let message = match &outcome {
        Ok(RouteReport { failure: None, .. }) => format!("Completed {api}."),
        Ok(RouteReport {
            failure: Some(error), ..
        })
        | Err(error) => output::job_message(&error.to_string()),
    };
    let job_id = record.map(|record| record.finish(status, cancelled, message, result));
    let (value, error) = match outcome {
        Ok(report) => (Some(report.value), report.failure),
        Err(_) if cancelled => (None, Some(CliError::Cancelled)),
        Err(error) => (None, Some(error)),
    };
    Ok(RouteReply { job_id, value, error })
}

/// The record of the one job of this call. Losing it costs a later reader the
/// answer, and no more, so the work carries on whatever the disk says.
struct JobRecord {
    store: JobStore,
    job: Job,
    started: Instant,
}

impl JobRecord {
    /// A folder without a manifest is no project, and is left as it is.
    fn start(project: &Path, api: &str) -> Option<Self> {
        if !project.join("acacia.toml").is_file() {
            return None;
        }
        let session = new_session_id();
        let store = JobStore::open(project, &session)
            .inspect_err(|error| {
                tracing::warn!(%error, project = %project.display(), "Cannot keep job records in the project");
            })
            .ok()?;
        let now = unix_now_ms();
        let record = Self {
            store,
            job: Job {
                job_id: JobId::new(&session, 1),
                label: api.to_owned(),
                status: JobStatus::Running,
                progress_percent: 0,
                message: format!("Running {api}."),
                cancellation_requested: false,
                result: None,
                queued_at_ms: now,
                started_at_ms: Some(now),
                duration_ms: None,
            },
            started: Instant::now(),
        };
        record.write();
        Some(record)
    }

    fn finish(mut self, status: JobStatus, cancellation_requested: bool, message: String, result: Value) -> JobId {
        let id = self.job.job_id.as_str();
        let result = output::bounded(result, DEFAULT_RUN_MAX_BYTES, &mut |text| {
            self.store
                .write_artifact(id, 1, text)
                .inspect_err(|error| tracing::warn!(%error, job = id, "Cannot keep the whole of a job's result"))
                .ok()
        });
        if status == JobStatus::Succeeded {
            self.job.progress_percent = 100;
        }
        self.job.status = status;
        self.job.message = message;
        self.job.cancellation_requested = cancellation_requested;
        self.job.result = Some(result);
        self.job.duration_ms = Some(duration_ms(self.started.elapsed()));
        self.write();
        self.job.job_id
    }

    fn write(&self) {
        if let Err(error) = self.store.write(&self.job) {
            tracing::warn!(%error, job = %self.job.job_id, "Cannot record a job");
        }
    }
}

#[cfg(test)]
#[path = "tests/routes/mod.rs"]
mod tests;
