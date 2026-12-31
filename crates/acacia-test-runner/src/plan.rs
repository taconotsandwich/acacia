//! The games beside a test, those of its Play plan and those it starts itself,
//! as the runner needs them: refused, built once for the run and started for
//! each case.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use acacia_test::{FailureKind, TestFailure, TestHost, TestInstanceRole, TestInstanceSpec, TestOptions};

use crate::TestTarget;

#[cfg(feature = "build")]
pub(crate) mod project;

/// What happened to the games beside a test.
///
/// It has no `Debug` form: a launch value can be a secret.
#[cfg_attr(
    not(any(test, feature = "build")),
    expect(dead_code, reason = "a runner that builds no games has none to tell of")
)]
pub(crate) enum GameEvent {
    /// A line that the game `instance` printed, or that is said about it.
    Line { instance: String, text: String },
    /// The game `instance` published the launch value `key`.
    Published {
        instance: String,
        key: String,
        value: String,
    },
    /// Everything the test's instance refers to has a value. Its game would
    /// start with these environment variables.
    Ready { environment: BTreeMap<String, String> },
    /// The games end, because the test cannot go on with them. `instance` is
    /// the one that is to blame, if it is one.
    Ended { instance: Option<String>, message: String },
    /// The answer to [`RunningGames::settle`].
    Settled,
}

/// The games that run beside one case. Dropping them ends them.
pub(crate) trait RunningGames {
    /// The name and the role of each game.
    fn games(&self) -> Vec<(String, TestInstanceRole)>;

    /// What happened next, after waiting up to `wait` for it.
    fn next_event(&self, wait: Duration) -> Option<GameEvent>;

    /// Ask for [`GameEvent::Settled`], which comes once the end of every game
    /// that ended before this call was told.
    fn settle(&self);

    /// End every game and return once none runs. What they printed until then
    /// can still be taken.
    fn stop(&mut self);
}

/// Starts a set of the games of its own for each case.
pub(crate) type StartGames = Box<dyn Fn() -> Result<Box<dyn RunningGames>, TestFailure>>;

/// The Play plans of a project, for one run of its tests.
pub(crate) trait PlayPlans {
    /// Whether `instance` of `plan` is a server. Refuses a plan that cannot run
    /// with a test in the place of `instance`.
    fn is_server(&mut self, plan: &str, instance: &str) -> Result<bool, TestFailure>;

    /// The games of `plan` without `instance`. Each role is built once for the
    /// run.
    fn build(&mut self, plan: &str, instance: &str, canceled: &AtomicBool) -> Result<StartGames, TestFailure>;

    /// The game that a test starts beside its own, alone: any end of it is told
    /// as one that the test cannot go on after. Its role is built once for the
    /// run.
    fn build_instance(&mut self, spec: &TestInstanceSpec, canceled: &AtomicBool) -> Result<StartGames, TestFailure>;
}

/// Opens the plans of the project at a path, for a run whose builds each take
/// at most the duration.
pub(crate) type OpenPlans = Arc<dyn Fn(&Path, Duration) -> Box<dyn PlayPlans> + Send + Sync>;

/// Refuse a test that cannot run beside the other games of its plan.
pub(crate) fn check_test(
    plans: &mut dyn PlayPlans,
    options: &TestOptions,
    target: TestTarget,
) -> Result<(), TestFailure> {
    let TestOptions { plan, instance, .. } = options;
    let capability = |message: String| Err(TestFailure::new(FailureKind::Capability, message));
    if options.host == TestHost::Editor {
        return capability(format!(
            "a test in the place of '{instance}' of the plan '{plan}' runs a game, and the Editor host runs none; \
             set the host to App or Player"
        ));
    }
    if target != TestTarget::Native {
        return capability(format!(
            "the other games of the plan '{plan}' run on this computer, and only a native test runs beside them; \
             run the test with the target native, not {}",
            target.as_str()
        ));
    }
    if plans.is_server(plan, instance)? {
        return Err(TestFailure::new(
            FailureKind::Setup,
            format!(
                "instance '{instance}' of the plan '{plan}' is a server, and the {:?} host runs a client; name an \
                 instance whose role is client",
                options.host
            ),
        ));
    }
    Ok(())
}

/// The plans of a runner that cannot build games.
pub(crate) struct UnavailablePlans;

impl PlayPlans for UnavailablePlans {
    fn is_server(&mut self, plan: &str, _: &str) -> Result<bool, TestFailure> {
        Err(unavailable(plan))
    }

    fn build(&mut self, plan: &str, _: &str, _: &AtomicBool) -> Result<StartGames, TestFailure> {
        Err(unavailable(plan))
    }

    fn build_instance(&mut self, spec: &TestInstanceSpec, _: &AtomicBool) -> Result<StartGames, TestFailure> {
        Err(TestFailure::new(
            FailureKind::Capability,
            format!("the instance '{}' requires {REQUIRED}", spec.name),
        ))
    }
}

/// What a runner that builds games is.
const REQUIRED: &str = "acacia-test-runner built with the `build` feature and a runner from `TestRunner::new`";

fn unavailable(plan: &str) -> TestFailure {
    TestFailure::new(
        FailureKind::Capability,
        format!("the other games of the plan '{plan}' require {REQUIRED}"),
    )
}
