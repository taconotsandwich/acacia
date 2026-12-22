//! A run of routes in this process, one step after another.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use acacia_editor_protocol::{
    EditorHostRequest,
    agentic::{RunArguments, check_arguments},
    jobs::{JobId, JobStatus, run_label},
    routes::{LauncherRoute, Route, RouteSpec, route_spec},
};
use acacia_launcher::store::LauncherStore;
use acacia_scripting_tools::{AgenticCall, RouteError, RouteScope};
use serde_json::{Value, json};

use super::{HostedRoute, ROUTES, RouteCall, RouteReply, RouteReport, job_record::JobRecord};
use crate::error::CliError;

#[cfg(feature = "acacia-agent")]
mod served;

/// The steps of one run, each known to be served here and to have arguments its
/// route takes, so a call that is refused fails before any step has run.
pub struct HostedRun {
    steps: Vec<Step>,
    label: String,
    is_batch: bool,
}

struct Step {
    spec: &'static RouteSpec,
    work: Work,
    request: EditorHostRequest,
    arguments: Value,
}

/// What this process does for a route.
enum Work {
    Hosted(&'static HostedRoute),
    Launcher(LauncherRoute, LauncherStore),
}

/// How a step ended: the result its job keeps, and what it failed with.
struct StepEnd {
    result: Value,
    failure: Option<CliError>,
}

impl HostedRun {
    /// Launcher routes act on `launcher`, and without one they are not served.
    pub fn of(run: &RunArguments, launcher: Option<&LauncherStore>) -> Result<Self, CliError> {
        super::load_registry();
        let steps = run
            .clone()
            .calls()?
            .into_iter()
            .map(|call| Step::of(call, launcher))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            label: run_label(steps.iter().map(|step| step.spec.api)),
            is_batch: run.batch.is_some(),
            steps,
        })
    }

    /// The record of this run in the foreground, as the work of `worker_job` or
    /// as a job of its own.
    pub fn record(&self, project: Option<&Path>, worker_job: Option<&JobId>) -> Result<Option<JobRecord>, CliError> {
        Ok(match (worker_job, project) {
            (Some(job), project) => Some(JobRecord::of_worker(project.ok_or(CliError::ProjectRequired)?, job)?),
            (None, Some(project)) if self.leaves_record() => JobRecord::start(project, &self.label),
            (None, _) => None,
        })
    }

    /// Run the steps until one fails or they heed `cancellation`, and end their
    /// job in `record`.
    pub fn run(
        self,
        project: Option<&Path>,
        cancellation: &Arc<AtomicBool>,
        mut record: Option<JobRecord>,
    ) -> RouteReply {
        let total = self.steps.len();
        let mut results = Vec::with_capacity(total);
        let mut failure = None;
        for (done, step) in self.steps.into_iter().enumerate() {
            if done > 0
                && let Some(record) = &record
            {
                record.step_starts(step.spec.api, done, total);
            }
            let call = RouteCall {
                project,
                arguments: step.arguments,
                cancellation: Arc::clone(cancellation),
            };
            let end = if done > 0 && call.is_cancelled() {
                StepEnd::never_started()
            } else {
                StepEnd::of(step.work.run(&step.request, &call), call.is_cancelled())
            };
            if let Some(record) = &mut record {
                record.step_ended(end.result.clone());
            }
            results.push(end.result);
            failure = end.failure;
            if failure.is_some() {
                break;
            }
        }
        let status = match &failure {
            None => JobStatus::Succeeded,
            Some(CliError::Cancelled) => JobStatus::Cancelled,
            Some(_) => JobStatus::Failed,
        };
        let job_id = record.map(|record| {
            let error = results.last().and_then(|result| result["error"]["message"].as_str());
            let message = error.map_or_else(|| format!("Completed {}.", self.label), str::to_owned);
            record.finish(status, cancellation.load(Ordering::Acquire), &message, self.is_batch)
        });
        let value = if self.is_batch {
            Some(json!({"results":results,"stoppedOnError":failure.is_some()}))
        } else {
            results
                .pop()
                .and_then(|mut result| result.get_mut("value").map(Value::take))
        };
        RouteReply {
            job_id,
            value,
            error: failure,
            elsewhere: false,
        }
    }

    /// Launcher routes act on no project, and a read of a job's result is no job.
    fn leaves_record(&self) -> bool {
        self.steps
            .iter()
            .any(|step| step.spec.scope == RouteScope::Project && !matches!(step.spec.route, Route::Builtin(_)))
    }
}

impl Step {
    fn of(call: AgenticCall, launcher: Option<&LauncherStore>) -> Result<Self, CliError> {
        let (Some(spec), Some(work)) = (route_spec(&call.operation), Work::of(&call.operation, launcher)) else {
            return Err(CliError::RouteNotServed { api: call.operation });
        };
        Ok(Self {
            spec,
            work,
            request: check_arguments(spec, &call.args)?,
            arguments: call.args,
        })
    }
}

impl StepEnd {
    fn of(outcome: Result<RouteReport, CliError>, is_cancelled: bool) -> Self {
        let mut result = json!({});
        let error = match outcome {
            Ok(report) => {
                result["value"] = report.value;
                report.failure
            }
            // What cancelled work fails with is how it stopped.
            Err(error) if is_cancelled => {
                result["error"] = json!(RouteError::new("cancelled", error.to_string()));
                return Self {
                    result,
                    failure: Some(CliError::Cancelled),
                };
            }
            Err(error) => Some(error),
        };
        if let Some(error) = &error {
            result["error"] = json!(match error {
                CliError::RouteRefused(refusal) => refusal.clone(),
                CliError::Cancelled => RouteError::new("cancelled", error.to_string()),
                _ => RouteError::new("failed", error.to_string()),
            });
        }
        Self { result, failure: error }
    }

    fn never_started() -> Self {
        Self {
            result: json!({"error":RouteError::new("cancelled", "Invocation cancelled before its next step")}),
            failure: Some(CliError::Cancelled),
        }
    }
}

impl Work {
    fn of(api: &str, launcher: Option<&LauncherStore>) -> Option<Self> {
        match route_spec(api).map(|spec| spec.route) {
            Some(Route::Launcher(route)) => launcher.map(|launcher| Self::Launcher(route, launcher.clone())),
            _ => ROUTES.iter().find(|route| route.api == api).map(Self::Hosted),
        }
    }

    fn run(&self, request: &EditorHostRequest, call: &RouteCall) -> Result<RouteReport, CliError> {
        let (route, launcher) = match self {
            Self::Hosted(route) => return (route.run)(call),
            Self::Launcher(route, launcher) => (*route, launcher),
        };
        let response = acacia_launcher::routes::dispatch(launcher, route, request, &call.cancellation);
        match response.error {
            Some(error) => Err(CliError::RouteFailed { message: error.message }),
            None => Ok(RouteReport {
                value: serde_json::to_value(response.value)?,
                failure: None,
            }),
        }
    }
}
