//! The Play plans of `<name>.acaprj`, run as `acacia run --plan` runs them.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use acacia_build::{BuildProfile, EnvOverrides, TargetPlatform};
use acacia_project::manifest::ProjectManifest;
use acacia_run::{CompanionEvent, CompanionPlan, Companions, GameBuilds, RunError};
use acacia_test::{FailureKind, TestFailure};

use super::{GameEvent, PlayPlans, RunningGames, StartGames};
use crate::{
    TestBuildRequest,
    build::{build_failure, setup},
};

/// How long a cancelled run waits at most until its build is told.
const CANCELLATION_POLL: Duration = Duration::from_millis(50);

pub(crate) struct ProjectPlans {
    project: PathBuf,
    build_timeout: Duration,
    overrides: EnvOverrides,
    builds: Option<GameBuilds>,
}

impl ProjectPlans {
    pub(crate) fn new(project: &Path, build_timeout: Duration, overrides: EnvOverrides) -> Self {
        Self {
            project: project.to_owned(),
            build_timeout,
            overrides,
            builds: None,
        }
    }

    fn resolve(&self, plan: &str, instance: &str) -> Result<CompanionPlan, TestFailure> {
        let manifest = ProjectManifest::load(&self.project).map_err(setup)?;
        CompanionPlan::resolve(&manifest, plan, instance).map_err(run_failure)
    }
}

impl PlayPlans for ProjectPlans {
    fn is_server(&mut self, plan: &str, instance: &str) -> Result<bool, TestFailure> {
        Ok(self.resolve(plan, instance)?.replaced().role().is_server())
    }

    fn build(&mut self, plan: &str, instance: &str, canceled: &AtomicBool) -> Result<StartGames, TestFailure> {
        let companions = self.resolve(plan, instance)?;
        let target = TargetPlatform::detect_native_host()
            .ok_or_else(|| setup("no game of a plan can be built for this host"))?;
        let deadline = TestBuildRequest {
            timeout: self.build_timeout,
            ..Default::default()
        }
        .deadline()?;
        let builds = self
            .builds
            .get_or_insert_with(|| GameBuilds::new(&self.project, BuildProfile::Dev, target, self.overrides.clone()));
        let launch = build_until(deadline, canceled, |stopped| {
            companions.build(builds, stopped).map_err(run_failure)
        })?;
        Ok(Box::new(move || {
            let companions = launch.start().map_err(run_failure)?;
            Ok(Box::new(companions) as Box<dyn RunningGames>)
        }))
    }
}

/// Run `build` with a flag that is set, and so ends it, once the run is
/// cancelled or `deadline` is over.
fn build_until<T>(
    deadline: Instant,
    canceled: &AtomicBool,
    build: impl FnOnce(&Arc<AtomicBool>) -> Result<T, TestFailure>,
) -> Result<T, TestFailure> {
    let stopped = Arc::new(AtomicBool::new(false));
    let (building, built) = channel::<()>();
    let outcome = thread::scope(|scope| {
        let stop = &stopped;
        scope.spawn(move || {
            while built.recv_timeout(CANCELLATION_POLL) == Err(RecvTimeoutError::Timeout) {
                if canceled.load(Ordering::Acquire) || Instant::now() >= deadline {
                    stop.store(true, Ordering::Release);
                    return;
                }
            }
        });
        let outcome = build(&stopped);
        drop(building);
        outcome
    });
    outcome.map_err(|failure| {
        if !stopped.load(Ordering::Acquire) {
            return failure;
        }
        let kind = if canceled.load(Ordering::Acquire) {
            FailureKind::Canceled
        } else {
            FailureKind::Timeout
        };
        TestFailure::new(
            kind,
            format!("building the other games of the plan was stopped: {}", failure.message),
        )
    })
}

fn run_failure(error: RunError) -> TestFailure {
    match error {
        RunError::Build(error) => build_failure(error),
        error => setup(error),
    }
}

fn game_event(event: CompanionEvent) -> GameEvent {
    match event {
        CompanionEvent::Line { instance, text } => GameEvent::Line { instance, text },
        CompanionEvent::Ready { environment } => GameEvent::Ready { environment },
        CompanionEvent::Ended(error) => GameEvent::Ended {
            instance: error.instance_exit().map(|exit| exit.instance.clone()),
            message: error.to_string(),
        },
        CompanionEvent::Settled => GameEvent::Settled,
    }
}

impl RunningGames for Companions {
    fn next_event(&self, wait: Duration) -> Option<GameEvent> {
        Companions::next_event(self, wait).map(game_event)
    }

    fn settle(&self) {
        Companions::settle(self);
    }

    fn stop(&mut self) {
        Companions::stop(self);
    }
}

#[cfg(test)]
#[path = "../tests/plan/project.rs"]
mod tests;
