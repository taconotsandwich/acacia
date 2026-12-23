use acacia_run::InstanceExit;
use acacia_test::FailureKind;

use super::*;

/// Longer than anything here may take.
const RUN_LIMIT: Duration = Duration::from_secs(60);

/// A project with a duel of a server and a client, and a plan of one instance.
fn project() -> (tempfile::TempDir, ProjectPlans) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[project]\nname = 'plans'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n\
         [[plans.duel.instance]]\nname = 'server'\nrole = 'server'\n\
         [[plans.duel.instance]]\nname = 'client'\n\
         [[plans.solo.instance]]\nname = 'solo'\n",
    )
    .unwrap();
    let plans = ProjectPlans::new(directory.path(), RUN_LIMIT, EnvOverrides::default());
    (directory, plans)
}

fn next(games: &dyn RunningGames) -> GameEvent {
    games.next_event(RUN_LIMIT).expect("the games tell something")
}

#[test]
fn an_instance_is_a_server_by_the_role_it_has_in_the_plan() {
    let (_directory, mut plans) = project();
    assert!(plans.is_server("duel", "server").unwrap());
    assert!(!plans.is_server("duel", "client").unwrap());
}

#[test]
fn a_plan_is_refused_with_the_words_of_a_plan_run() {
    let (directory, mut plans) = project();
    let manifest = ProjectManifest::load(directory.path()).unwrap();
    for (plan, instance) in [("versus", "client"), ("duel", "browser")] {
        let expected = CompanionPlan::resolve(&manifest, plan, instance).err().unwrap();
        let running = AtomicBool::new(false);
        let built = plans.build(plan, instance, &running).err();
        for failure in [plans.is_server(plan, instance).unwrap_err(), built.unwrap()] {
            assert_eq!(
                (failure.kind, failure.message),
                (FailureKind::Setup, expected.to_string())
            );
        }
    }
    std::fs::remove_file(directory.path().join("acacia.toml")).unwrap();
    assert_eq!(plans.is_server("duel", "client").unwrap_err().kind, FailureKind::Setup);
}

#[test]
fn the_companions_of_a_plan_tell_the_launch_values_and_that_they_settled() {
    let (_directory, mut plans) = project();
    let start = plans.build("solo", "solo", &AtomicBool::new(false)).unwrap();
    let mut games = start().unwrap();
    let GameEvent::Ready { environment } = next(games.as_ref()) else {
        panic!("a test that refers to nothing is ready at once");
    };
    assert_eq!(environment["ACACIA_INSTANCE_NAME"], "solo");
    games.settle();
    assert!(matches!(next(games.as_ref()), GameEvent::Settled));
    games.stop();
    assert!(games.next_event(Duration::ZERO).is_none());
}

#[cfg(unix)]
#[test]
fn an_end_names_the_game_that_is_to_blame_if_one_is() {
    use std::os::unix::process::ExitStatusExt;
    let exit = InstanceExit {
        instance: "server".into(),
        status: std::process::ExitStatus::from_raw(3 << 8),
    };
    let error = RunError::PlanCompanionEnded { exit };
    let expected = error.to_string();
    let GameEvent::Ended { instance, message } = game_event(CompanionEvent::Ended(error)) else {
        panic!("an end stays an end");
    };
    assert_eq!((instance.as_deref(), message), (Some("server"), expected));
    let GameEvent::Ended { instance, message } = game_event(CompanionEvent::Ended(RunError::Interrupted)) else {
        panic!("an end stays an end");
    };
    assert_eq!((instance, message.as_str()), (None, "run interrupted"));
}

#[test]
fn a_line_keeps_its_instance_and_its_text() {
    let event = CompanionEvent::Line {
        instance: "server".into(),
        text: "ready".into(),
    };
    let GameEvent::Line { instance, text } = game_event(event) else {
        panic!("a line stays a line");
    };
    assert_eq!((instance.as_str(), text.as_str()), ("server", "ready"));
}

/// A build that ends only once it is told to.
fn endless(stopped: &Arc<AtomicBool>) -> Result<(), TestFailure> {
    let limit = Instant::now() + RUN_LIMIT;
    while !stopped.load(Ordering::Acquire) {
        assert!(Instant::now() < limit, "the build was not told to end");
        thread::sleep(Duration::from_millis(5));
    }
    Err(run_failure(RunError::Interrupted))
}

#[test]
fn a_build_ends_with_the_run_and_with_its_time_and_says_which() {
    let later = Instant::now() + 2 * RUN_LIMIT;
    let canceled = build_until(later, &AtomicBool::new(true), endless).unwrap_err();
    assert_eq!(canceled.kind, FailureKind::Canceled);
    let soon = Instant::now() + Duration::from_millis(100);
    let late = build_until(soon, &AtomicBool::new(false), endless).unwrap_err();
    assert!(Instant::now() >= soon);
    assert_eq!(late.kind, FailureKind::Timeout);
    assert_eq!(
        late.message,
        "building the other games of the plan was stopped: run interrupted"
    );
}

#[test]
fn a_build_that_ends_by_itself_keeps_its_outcome() {
    let later = Instant::now() + 2 * RUN_LIMIT;
    let running = AtomicBool::new(false);
    assert_eq!(build_until(later, &running, |_| Ok(7)).unwrap(), 7);
    let error = || acacia_process_supervisor::ProcessRunError::cleanup_failure("building the server", "it stays");
    let failure = build_until(later, &running, |_| {
        let error = acacia_build::error::BuildError::Process(error());
        Err::<(), _>(run_failure(RunError::Build(error)))
    })
    .unwrap_err();
    assert_eq!(
        (failure.kind, failure.message),
        (FailureKind::Infrastructure, error().to_string())
    );
    let failure = build_until(later, &running, |_| Err::<(), _>(run_failure(RunError::WebOnlyFlags))).unwrap_err();
    assert_eq!(
        (failure.kind, failure.message),
        (FailureKind::Setup, RunError::WebOnlyFlags.to_string())
    );
}
