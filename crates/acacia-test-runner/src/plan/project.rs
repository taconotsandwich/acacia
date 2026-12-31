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

use acacia_asset::RuntimeRole;
use acacia_build::{BuildProfile, EnvOverrides, TargetPlatform};
use acacia_project::{
    manifest::ProjectManifest,
    play_plan::{InstanceSpec, InstanceTarget, InstanceView, PlayPlan},
};
use acacia_run::{CompanionEvent, CompanionLaunch, CompanionPlan, Companions, GameBuilds, RunError};
use acacia_test::{FailureKind, TestFailure, TestInstanceRole, TestInstanceSpec, TestPresentation};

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

    /// Build with `build` what the run does not hold yet, within the limit of
    /// a build and until the run is cancelled.
    fn launch(
        &mut self,
        canceled: &AtomicBool,
        build: impl FnOnce(&mut GameBuilds, &Arc<AtomicBool>) -> Result<CompanionLaunch, TestFailure>,
    ) -> Result<StartGames, TestFailure> {
        let target = TargetPlatform::detect_native_host()
            .ok_or_else(|| setup("no game beside a test can be built for this host"))?;
        let deadline = TestBuildRequest {
            timeout: self.build_timeout,
            ..Default::default()
        }
        .deadline()?;
        let builds = self
            .builds
            .get_or_insert_with(|| GameBuilds::new(&self.project, BuildProfile::Dev, target, self.overrides.clone()));
        let launch = build_until(deadline, canceled, |stopped| build(builds, stopped))?;
        Ok(Box::new(move || {
            let games = launch
                .instances()
                .map(|instance| (instance.name().to_owned(), test_role(instance.role())))
                .collect();
            let companions = launch.start().map_err(run_failure)?;
            Ok(Box::new(ProjectGames { companions, games }) as Box<dyn RunningGames>)
        }))
    }
}

fn test_role(role: RuntimeRole) -> TestInstanceRole {
    if role.is_server() {
        TestInstanceRole::Server
    } else {
        TestInstanceRole::Client
    }
}

/// The instance of a plan that starts the game `spec` asks for.
fn instance_spec(spec: &TestInstanceSpec) -> Result<InstanceSpec, TestFailure> {
    let view = match (spec.role, spec.presentation) {
        (TestInstanceRole::Server, _) => None,
        (TestInstanceRole::Client, TestPresentation::Headless) => Some(InstanceView::Headless),
        (TestInstanceRole::Client, TestPresentation::Windowed) => Some(InstanceView::Window),
        (TestInstanceRole::Client, presentation) => {
            return Err(TestFailure::new(
                FailureKind::Capability,
                format!(
                    "the instance '{}' cannot be presented {presentation:?}: a game beside a test is Headless or \
                     Windowed",
                    spec.name
                ),
            ));
        }
    };
    Ok(InstanceSpec {
        name: spec.name.clone(),
        count: 1,
        role: match spec.role {
            TestInstanceRole::Server => RuntimeRole::Server,
            TestInstanceRole::Client => RuntimeRole::Client,
        },
        target: InstanceTarget::Native,
        world: spec.fixture.clone(),
        view,
        essential: true,
        launch: spec.launch_values.clone(),
    })
}

impl PlayPlans for ProjectPlans {
    fn is_server(&mut self, plan: &str, instance: &str) -> Result<bool, TestFailure> {
        Ok(self.resolve(plan, instance)?.replaced().role().is_server())
    }

    fn build(&mut self, plan: &str, instance: &str, canceled: &AtomicBool) -> Result<StartGames, TestFailure> {
        let companions = self.resolve(plan, instance)?;
        self.launch(canceled, |builds, stopped| {
            companions.build(builds, stopped).map_err(run_failure)
        })
    }

    fn build_instance(&mut self, spec: &TestInstanceSpec, canceled: &AtomicBool) -> Result<StartGames, TestFailure> {
        let plan = PlayPlan {
            instances: vec![instance_spec(spec)?],
        };
        let resolved = plan
            .resolve()
            .map_err(|error| setup(format!("the instance '{}' cannot be started: {error}", spec.name)))?;
        let [instance] = resolved.instances() else {
            return Err(setup(format!("the instance '{}' is not one game", spec.name)));
        };
        self.launch(canceled, |builds, stopped| {
            builds.build_instance(instance, stopped).map_err(run_failure)
        })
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
            format!("building the games beside the test was stopped: {}", failure.message),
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
        CompanionEvent::Published { instance, key, value } => GameEvent::Published { instance, key, value },
        CompanionEvent::Ready { environment } => GameEvent::Ready { environment },
        CompanionEvent::Ended(error) => GameEvent::Ended {
            instance: error.instance_exit().map(|exit| exit.instance.clone()),
            message: error.to_string(),
        },
        CompanionEvent::Settled => GameEvent::Settled,
    }
}

/// A set of games that `acacia-run` supervises.
struct ProjectGames {
    companions: Companions,
    games: Vec<(String, TestInstanceRole)>,
}

impl RunningGames for ProjectGames {
    fn games(&self) -> Vec<(String, TestInstanceRole)> {
        self.games.clone()
    }

    fn next_event(&self, wait: Duration) -> Option<GameEvent> {
        self.companions.next_event(wait).map(game_event)
    }

    fn settle(&self) {
        self.companions.settle();
    }

    fn stop(&mut self) {
        self.companions.stop();
    }
}

#[cfg(test)]
#[path = "../tests/plan/project.rs"]
mod tests;
