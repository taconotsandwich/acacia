//! Tests beside the other games of their Play plan, with fake games and a shell
//! script for a worker.

use std::sync::Arc;

use acacia_test::{TestEvent, TestHost, TestLog, TestSessionResponse, WorkerResponse};

use super::{
    execution::{frame, progress},
    fake_games::{FakePlans, Journal, Step},
    *,
};
use crate::{
    TestTarget,
    plan::{PlayPlans, UnavailablePlans, check_test},
};

/// Stands for the number of the request that a script answers.
pub(super) const REQUEST: u64 = 424_242;

/// Stands for the identity of the case that a script runs.
pub(super) const CASE: &str = "the-case";

/// How a script worker judges after each frame whether its test passed.
const PASSES: &str = "[ $id -ge 2 ]";
const RUNS_ON: &str = "false";

const ENDED: &str = "'server' ended with exit status: 3 before the game beside it did";

fn line(message: &str) -> TestLog {
    TestLog {
        frame: 1,
        level: "info".into(),
        message: message.into(),
    }
}

fn print(instance: &'static str, text: &str) -> Step {
    Step::Print(instance, text.into())
}

/// The test `id` in the place of the client of the plan `duel`.
pub(super) fn planned(id: &str) -> TestDescriptor {
    let mut test = descriptor();
    test.id = id.into();
    test.options.plan = "duel".into();
    test.options.instance = "client".into();
    test
}

/// The answer to the request that a script handles.
pub(super) fn answer(response: String) -> String {
    response
        .replace(&format!("\"id\":{REQUEST}"), "\"id\":'$id'")
        .replace(&format!("\"id\":\"{CASE}\""), "\"id\":\"'$case'\"")
}

pub(super) fn finished(status: TestStatus, failures: Vec<TestFailure>) -> String {
    let mut descriptor = descriptor();
    descriptor.id = CASE.into();
    answer(frame(
        REQUEST,
        WorkerResponse::Session(Ok(TestSessionResponse::Finished {
            result: Box::new(TestResult {
                descriptor,
                status,
                frames: 2,
                fixed_ticks: 1,
                elapsed_ms: 1,
                failures,
                observations: vec![],
                measurements: vec![],
                artifacts: vec![],
                logs: vec![line("one"), line("two")],
            }),
        })),
    ))
}

/// A worker that answers every request until its test `passes`, a shell
/// condition, or is finished. It writes what it does to the journal.
fn worker(passes: &str) -> String {
    [
        "id=1\ncase=$(printf '%s' \"$request\" | sed 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/')\n",
        "world=${ACACIA_WORLD_STARTUP-its own world}\nview=${ACACIA_INSTANCE_VIEW-its own view}\n",
        "echo \"$case started with ${ACACIA_NET_CONNECT-nothing} in $world and $view\" >> journal\n",
        "while :; do\ncase \"$request\" in\n",
        "*'\"op\":\"finish\",\"cancel\":true'*)\necho \"$case canceled\" >> journal\n",
        &finished(
            TestStatus::Canceled,
            vec![TestFailure::new(FailureKind::Canceled, "test run canceled")],
        ),
        "break;;\n*'\"op\":\"finish\"'*)\n",
        &finished(TestStatus::Passed, vec![]),
        "break;;\nesac\ntouch running\nif ",
        passes,
        "; then\n",
        &answer(progress(REQUEST, TestStatus::Passed, 1, vec![line("one")])),
        "else\nsleep 0.01\n",
        &answer(progress(REQUEST, TestStatus::Running, 1, vec![])),
        "fi\nread -r request\nid=$((id + 1))\ndone\nread -r request\nid=$((id + 1))\n",
        "echo \"$case ended\" >> journal\n",
        &answer(frame(REQUEST, WorkerResponse::Stopped(Ok(())))),
    ]
    .concat()
}

/// A project with `tests`, whose workers run the script `worker` beside the
/// games of `plans`.
pub(super) fn project(
    tests: &[TestDescriptor],
    plans: FakePlans,
    worker: &str,
) -> (tempfile::TempDir, crate::TestRunner) {
    let discovered = frame(
        1,
        WorkerResponse::Session(Ok(TestSessionResponse::Discovered { tests: tests.to_vec() })),
    );
    let stopped = frame(2, WorkerResponse::Stopped(Ok(())));
    let (project, runner) = discovery::script_worker(format!(
        "#!/bin/sh\ncd '{}'\nread -r request\ncase \"$request\" in *'\"op\":\"discover\"'*)\n\
         {discovered}read -r request\n{stopped}exit 0;;\nesac\n{worker}",
        plans.journal.path("").display()
    ));
    let runner = runner.with_play_plans(Arc::new(move |_, _| {
        plans.journal.write("plans opened");
        Box::new(plans.clone())
    }));
    (project, runner)
}

/// The report of a run with one planned test, and the journal.
fn run(steps: &[Step], worker: &str) -> (TestRunReport, Vec<String>) {
    let journal = Journal::new();
    let (project, runner) = project(&[planned("duel")], FakePlans::new(&journal, steps), worker);
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    (report, journal.lines())
}

fn messages(result: &TestResult) -> Vec<&str> {
    result.logs.iter().map(|line| line.message.as_str()).collect()
}

#[test]
fn a_test_starts_with_its_launch_values_once_they_are_published_and_its_games_end_after_it() {
    let journal = Journal::new();
    let steps = [
        print("client", "waits for 'net.bound.quic' of 'server'"),
        Step::Await("go"),
        print("server", "published net.bound.quic"),
        Step::Publish,
        Step::AwaitStop,
        print("server", "saving"),
        Step::End(Some("server"), ENDED),
    ];
    let (project, runner) = project(&[planned("duel")], FakePlans::new(&journal, &steps), &worker(PASSES));
    let mut told = Vec::new();
    let report = runner
        .run(&TestRunRequest::new(project.path()), |event| {
            if let TestEvent::Log { message, .. } = event {
                if message.starts_with("[client] waits") {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    journal.write("values awaited");
                    std::fs::write(journal.path("go"), "").unwrap();
                }
                told.push(message);
            }
        })
        .unwrap();
    assert!(report.passed(), "{report:?}");
    assert_eq!(
        journal.lines(),
        [
            "plans opened",
            "duel built without client",
            "games started",
            "values awaited",
            "values published",
            "duel started with quic://127.0.0.1:7777 in its own world and its own view",
            "duel ended",
            "games stopped",
        ]
    );
    let result = &report.results[0];
    assert_eq!(
        messages(result),
        [
            "[client] waits for 'net.bound.quic' of 'server'",
            "[server] published net.bound.quic",
            "one",
            "two",
            "[server] saving",
        ]
    );
    assert_eq!(told, messages(result));
    let frames: Vec<u64> = result.logs.iter().map(|line| line.frame).collect();
    assert_eq!(frames, [0, 0, 1, 1, 2]);
}

#[test]
fn two_tests_of_a_plan_share_its_builds_and_not_its_games() {
    let journal = Journal::new();
    let (project, runner) = project(
        &[planned("first"), planned("second")],
        FakePlans::new(&journal, &[Step::Publish]),
        &worker(PASSES),
    );
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    assert!(report.passed(), "{report:?}");
    let case = |id: &str| {
        [
            "duel built without client".to_owned(),
            "games started".to_owned(),
            "values published".to_owned(),
            format!("{id} started with quic://127.0.0.1:7777 in its own world and its own view"),
            format!("{id} ended"),
            "games stopped".to_owned(),
        ]
    };
    let mut expected = vec!["plans opened".to_owned()];
    expected.extend(case("first"));
    expected.extend(case("second"));
    assert_eq!(journal.lines(), expected);
}

#[test]
fn a_game_that_ends_while_the_test_runs_fails_it_by_name_with_its_last_lines() {
    let mut steps = vec![Step::Publish, Step::Await("running")];
    steps.extend((1..=25).map(|number| print("server", &format!("line {number}"))));
    steps.extend([print("bot", "idles"), Step::End(Some("server"), ENDED)]);
    let (report, journal) = run(&steps, &worker(RUNS_ON));
    let result = &report.results[0];
    assert_eq!(result.status, TestStatus::Failed);
    let [failure] = &*result.failures else {
        panic!("{:?}", result.failures);
    };
    let last_lines: String = (6..=25).map(|number| format!("\n  line {number}")).collect();
    assert_eq!(failure.kind, FailureKind::Infrastructure);
    assert_eq!(failure.message, format!("{ENDED}\nits last lines:{last_lines}"));
    assert_eq!(failure.source, Some(descriptor().source));
    assert_eq!((failure.frame, failure.fixed_tick), (Some(2), Some(1)));
    assert_eq!(
        result
            .logs
            .iter()
            .filter(|line| line.message.starts_with("[server] line"))
            .count(),
        25
    );
    assert_eq!(journal[5..], ["duel canceled", "duel ended", "games stopped"]);
}

#[test]
fn a_game_that_ended_before_the_test_did_fails_a_test_that_passed() {
    let steps = [
        Step::Publish,
        Step::AwaitSettle,
        print("server", "out of memory"),
        Step::End(Some("server"), ENDED),
    ];
    let (report, journal) = run(&steps, &worker(PASSES));
    let result = &report.results[0];
    assert_eq!(result.status, TestStatus::Failed);
    let [failure] = &*result.failures else {
        panic!("{:?}", result.failures);
    };
    assert_eq!(failure.message, format!("{ENDED}\nits last lines:\n  out of memory"));
    assert_eq!(messages(result), ["one", "[server] out of memory", "two"]);
    assert_eq!(journal[5..], ["duel ended", "games stopped"]);
}

#[test]
fn a_game_that_ended_is_named_before_the_worker_that_died_with_it() {
    let steps = [Step::Publish, Step::AwaitSettle, Step::End(Some("server"), ENDED)];
    let (report, journal) = run(&steps, "exit 9\n");
    let failures = &report.results[0].failures;
    assert_eq!(failures[0].message, ENDED);
    assert!(
        failures[1]
            .message
            .starts_with("loading the project and starting the test failed: "),
        "{failures:?}"
    );
    assert_eq!(journal.last().unwrap(), "games stopped");
}

#[test]
fn games_that_end_before_the_test_starts_fail_it_without_a_worker() {
    for (end, message) in [
        (
            Step::End(Some("server"), ENDED),
            format!("{ENDED}\nits last lines:\n  no free port"),
        ),
        (
            Step::End(None, "'bot' could not be started"),
            "'bot' could not be started".into(),
        ),
    ] {
        let (report, journal) = run(&[print("server", "no free port"), end], &worker(PASSES));
        let result = &report.results[0];
        assert_eq!(result.status, TestStatus::Failed);
        let [failure] = &*result.failures else {
            panic!("{:?}", result.failures);
        };
        assert_eq!((failure.message.as_str(), failure.frame), (message.as_str(), Some(0)));
        assert_eq!(messages(result), ["[server] no free port"]);
        assert_eq!(
            journal,
            [
                "plans opened",
                "duel built without client",
                "games started",
                "games stopped"
            ]
        );
    }
}

#[test]
fn a_canceled_run_ends_the_games_of_its_test_and_builds_none_for_the_next() {
    let waits = [print("server", "loads"), Step::Await("never")];
    let runs = [Step::Publish, Step::Await("running"), print("server", "loads")];
    let started = "first started with quic://127.0.0.1:7777 in its own world and its own view";
    for (steps, worked) in [
        (&waits[..], &[][..]),
        (&runs, &["values published", started, "first canceled", "first ended"]),
    ] {
        let journal = Journal::new();
        let (project, runner) = project(
            &[planned("first"), planned("second")],
            FakePlans::new(&journal, steps),
            &worker(RUNS_ON),
        );
        let mut run_id = String::new();
        let report = runner
            .run(&TestRunRequest::new(project.path()), |event| match event {
                TestEvent::RunStarted { run_id: id } => run_id = id,
                TestEvent::Log { message, .. } if message == "[server] loads" => assert!(runner.cancel(&run_id)),
                _ => {}
            })
            .unwrap();
        assert_eq!(report.status(), TestStatus::Canceled, "{report:?}");
        assert_eq!(report.results.len(), 2);
        let mut expected = vec!["plans opened", "duel built without client", "games started"];
        expected.extend(worked);
        expected.push("games stopped");
        assert_eq!(journal.lines(), expected);
    }
}

#[test]
fn a_test_that_hangs_leaves_no_game_behind() {
    let journal = Journal::new();
    let mut test = planned("duel");
    test.options.timeout_milliseconds = 200;
    let hangs = format!(
        "touch running\n{}read -r request\nsleep 60\n",
        progress(1, TestStatus::Running, 0, vec![])
    );
    let steps = [Step::Publish, Step::Await("running"), print("server", "client joined")];
    let (project, runner) = project(&[test], FakePlans::new(&journal, &steps), &hangs);
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    let result = &report.results[0];
    assert_eq!(result.failures[0].kind, FailureKind::Timeout, "{result:?}");
    assert_eq!(messages(result), ["[server] client joined"]);
    assert_eq!(journal.lines().last().unwrap(), "games stopped");
}

#[test]
fn a_game_that_cannot_be_built_ends_the_run_as_an_image_does() {
    let journal = Journal::new();
    let mut plans = FakePlans::new(&journal, &[]);
    plans.built = Err(TestFailure::new(FailureKind::Setup, "the server does not compile"));
    let (project, runner) = project(&[planned("duel")], plans, &worker(PASSES));
    let failure = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap_err();
    assert_eq!(failure.message, "the server does not compile");
    assert_eq!(journal.lines(), ["plans opened", "duel built without client"]);
}

#[test]
fn a_test_that_cannot_run_beside_its_plan_is_told_what_to_change() {
    let unknown = TestFailure::new(FailureKind::Setup, "the project has no plan 'duel'");
    let refused = |host, target, is_server| {
        let mut plans = FakePlans::new(&Journal::new(), &[]);
        plans.is_server = is_server;
        let mut options = planned("duel").options;
        options.host = host;
        check_test(&mut plans, &options, target).map_err(|failure| (failure.kind, failure.message))
    };
    for (host, target, is_server, kind, message) in [
        (
            TestHost::Editor,
            TestTarget::Native,
            Ok(false),
            FailureKind::Capability,
            "a test in the place of 'client' of the plan 'duel' runs a game, and the Editor host runs none; set the \
             host to App or Player",
        ),
        (
            TestHost::Player,
            TestTarget::Web,
            Ok(false),
            FailureKind::Capability,
            "the other games of the plan 'duel' run on this computer, and only a native test runs beside them; run \
             the test with the target native, not web",
        ),
        (
            TestHost::Player,
            TestTarget::Native,
            Ok(true),
            FailureKind::Setup,
            "instance 'client' of the plan 'duel' is a server, and the Player host runs a client; name an instance \
             whose role is client",
        ),
        (
            TestHost::App,
            TestTarget::Native,
            Err(unknown.clone()),
            FailureKind::Setup,
            "the project has no plan 'duel'",
        ),
    ] {
        assert_eq!(refused(host, target, is_server), Err((kind, message.to_owned())));
    }
    for host in [TestHost::App, TestHost::Player] {
        assert_eq!(refused(host, TestTarget::Native, Ok(false)), Ok(()));
    }
}

#[test]
fn a_refused_test_fails_before_anything_is_built_and_the_others_run() {
    let journal = Journal::new();
    let mut plain = descriptor();
    plain.id = "plain".into();
    let mut plans = FakePlans::new(&journal, &[]);
    plans.is_server = Ok(true);
    let (project, runner) = project(&[planned("duel"), plain], plans, &worker(PASSES));
    let mut events = Vec::new();
    let report = runner
        .run(&TestRunRequest::new(project.path()), |event| events.push(event))
        .unwrap();
    let [refused, passed] = &*report.results else {
        panic!("{report:?}");
    };
    assert!(passed.passed(), "{passed:?}");
    assert_eq!(refused.status, TestStatus::Failed);
    assert_eq!(refused.failures.len(), 1);
    assert_eq!(refused.failures[0].kind, FailureKind::Setup);
    assert_eq!(refused.failures[0].source, Some(descriptor().source));
    assert_eq!(
        journal.lines(),
        [
            "plans opened",
            "plain started with nothing in its own world and its own view",
            "plain ended"
        ]
    );
    let of_refused = events.iter().filter(|event| match event {
        TestEvent::Started { id } => id == "duel",
        TestEvent::Finished { result } => result.descriptor.id == "duel",
        _ => false,
    });
    assert_eq!(of_refused.count(), 2);
}

#[test]
fn the_host_and_the_target_of_the_request_count_for_a_planned_test() {
    for (host, target, message) in [
        (Some(TestHost::Editor), TestTarget::Native, "the Editor host runs none"),
        (None, TestTarget::Web, "with the target native, not web"),
    ] {
        let journal = Journal::new();
        let mut test = planned("duel");
        test.language = TestLanguage::Csharp;
        let (project, runner) = project(&[test], FakePlans::new(&journal, &[]), &worker(PASSES));
        let mut request = TestRunRequest::new(project.path());
        request.host = host;
        request.target = target;
        let report = runner.run(&request, |_| {}).unwrap();
        let failure = &report.results[0].failures[0];
        assert_eq!(failure.kind, FailureKind::Capability);
        assert!(failure.message.contains(message), "{failure}");
        assert_eq!(journal.lines(), ["plans opened"]);
    }
}

#[test]
fn a_runner_that_builds_no_games_refuses_a_planned_test() {
    let journal = Journal::new();
    let (project, _) = project(&[planned("duel")], FakePlans::new(&journal, &[]), &worker(PASSES));
    let image = crate::TestImage::native(project.path().join("worker"));
    let runner = crate::TestRunner::with_builder(move |_, _, _| Ok(image.clone()));
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    let failure = &report.results[0].failures[0];
    assert_eq!(failure.kind, FailureKind::Capability);
    assert!(
        failure
            .message
            .starts_with("the other games of the plan 'duel' require "),
        "{failure}"
    );
    let build = UnavailablePlans.build("duel", "client", &Default::default());
    assert_eq!(build.err().unwrap().message, failure.message);
    assert!(journal.lines().is_empty());
}
