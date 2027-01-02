//! Tests that start games beside their own, with fake games and a shell script
//! for a worker.

use std::time::{Duration, Instant};

use acacia_test::{
    TestCommand, TestEvent, TestInstanceEvent, TestInstanceRole, TestInstanceSpec, TestProgress, TestSessionResponse,
    WorkerResponse,
};

use super::{
    execution::frame,
    fake_games::{FakePlans, Journal, Step},
    plan::{REQUEST, answer, finished, planned, project},
    *,
};
use crate::plan::{PlayPlans, UnavailablePlans};

/// Longer than anything here may take.
const RUN_LIMIT: Duration = Duration::from_secs(60);

const ENDED: &str = "'server' ended with exit status: 3 before the game beside it did";
const BOUND: &str = "net.bound.quic";

fn print(instance: &'static str, text: &str) -> Step {
    Step::Print(instance, text.into())
}

/// The command that starts `name`, a server if it is named so.
fn spawn(name: &str) -> TestCommand {
    let spec = if name == "server" {
        TestInstanceSpec::server(name)
    } else {
        TestInstanceSpec::client(name)
    };
    TestCommand::SpawnInstance { spec, source: None }
}

fn stop(name: &str) -> TestCommand {
    TestCommand::StopInstance { name: name.into() }
}

fn wait(name: &str, key: &str, timeout_ms: u64) -> TestCommand {
    TestCommand::AwaitLaunchValue {
        name: name.into(),
        key: key.into(),
        timeout_ms,
        source: None,
    }
}

fn started(name: &str, role: TestInstanceRole) -> TestInstanceEvent {
    TestInstanceEvent::Started {
        name: name.into(),
        role,
    }
}

/// The answer of a test that runs on and asks `commands` of its runner.
fn asks(commands: Vec<TestCommand>) -> String {
    answer(frame(
        REQUEST,
        WorkerResponse::Session(Ok(TestSessionResponse::Progress {
            state: TestProgress {
                status: TestStatus::Running,
                frames: 1,
                fixed_ticks: 0,
                failures: vec![],
                commands,
                logs: vec![],
            },
        })),
    ))
}

/// A worker whose test asks `frames[n]` in its answer to request `n + 1`, and
/// then passes, or runs on if it does not `pass`. It writes each request to
/// advance to the file `told`.
fn worker(frames: &[Vec<TestCommand>], pass: bool) -> String {
    let passed = TestProgress {
        status: TestStatus::Passed,
        frames: 2,
        fixed_ticks: 1,
        failures: vec![],
        commands: vec![],
        logs: vec![],
    };
    let passed = answer(frame(
        REQUEST,
        WorkerResponse::Session(Ok(TestSessionResponse::Progress { state: passed })),
    ));
    let mut script = [
        "id=1\ncase=$(printf '%s' \"$request\" | sed 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/')\n",
        "while :; do\ncase \"$request\" in\n",
        "*'\"op\":\"finish\",\"cancel\":true'*)\necho \"$case canceled\" >> journal\n",
        &finished(
            TestStatus::Canceled,
            vec![TestFailure::new(FailureKind::Canceled, "test run canceled")],
        ),
        "break;;\n*'\"op\":\"finish\"'*)\n",
        &finished(TestStatus::Passed, vec![]),
        "break;;\n*'\"op\":\"advance'*)\nprintf '%s\\n' \"$request\" >> told;;\nesac\ncase $id in\n",
    ]
    .concat();
    for (index, commands) in frames.iter().enumerate() {
        script.push_str(&format!("{})\n{};;\n", index + 1, asks(commands.clone()).trim_end()));
    }
    script.push_str("*)\ntouch running\n");
    if pass {
        script.push_str(&passed);
    } else {
        script.push_str("sleep 0.01\n");
        script.push_str(&asks(vec![]));
    }
    script.push_str(";;\nesac\nread -r request\nid=$((id + 1))\ndone\nread -r request\nid=$((id + 1))\n");
    script.push_str("echo \"$case ended\" >> journal\n");
    script.push_str(&answer(frame(REQUEST, WorkerResponse::Stopped(Ok(())))));
    script
}

/// What a worker was asked with each request to advance: the events and the
/// pause, both nothing for a request that has none.
fn told(journal: &Journal) -> Vec<(Vec<TestInstanceEvent>, u64)> {
    fn request(value: &serde_json::Value) -> Option<&serde_json::Value> {
        match value {
            serde_json::Value::Object(fields) if fields.contains_key("op") => Some(value),
            serde_json::Value::Object(fields) => fields.values().find_map(request),
            _ => None,
        }
    }
    let written = std::fs::read_to_string(journal.path("told")).unwrap_or_default();
    written
        .lines()
        .map(|line| {
            let envelope: serde_json::Value = serde_json::from_str(line).unwrap();
            let request = request(&envelope).unwrap();
            if request["op"] == "advance" {
                return (Vec::new(), 0);
            }
            assert_eq!(request["op"], "advance_instances");
            let events = serde_json::from_value(request["events"].clone()).unwrap();
            (events, request["paused_ms"].as_u64().unwrap())
        })
        .collect()
}

/// A test without a plan, named `solo`.
fn solo() -> TestDescriptor {
    let mut test = descriptor();
    test.id = "solo".into();
    test
}

/// Plans whose instances do `instances`, and whose plan `duel` does `steps`.
fn plans(journal: &Journal, steps: &[Step], instances: &[(&'static str, &[Step])]) -> FakePlans {
    let mut plans = FakePlans::new(journal, steps);
    plans.instances = instances.iter().map(|(name, steps)| (*name, steps.to_vec())).collect();
    plans
}

/// What a run leaves behind for as long as it is held.
struct Kept {
    journal: Journal,
    /// The folder that holds what the instances printed.
    _project: tempfile::TempDir,
}

/// The report of a run of `test`, whose instances do `instances`, the lines
/// of its journal, and what it leaves behind.
fn run(
    test: TestDescriptor,
    instances: &[(&'static str, &[Step])],
    worker: &str,
) -> (TestRunReport, Vec<String>, Kept) {
    let journal = Journal::new();
    let (project, runner) = project(&[test], plans(&journal, &[Step::Publish], instances), worker);
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    let lines = journal.lines();
    let kept = Kept {
        journal,
        _project: project,
    };
    (report, lines, kept)
}

/// The only failure of the only case of `report`.
fn failure(report: &TestRunReport) -> &TestFailure {
    let result = &report.results[0];
    assert_eq!(result.status, TestStatus::Failed);
    let [failure] = &*result.failures else {
        panic!("{:?}", result.failures);
    };
    failure
}

/// What the instances of the only case of `report` printed, by the end of the
/// path of each file.
fn outputs(report: &TestRunReport) -> Vec<(String, String)> {
    let artifacts = &report.results[0].artifacts;
    artifacts
        .iter()
        .map(|path| {
            let path = std::path::Path::new(path);
            let end: Vec<_> = path.components().rev().take(4).collect();
            let end: std::path::PathBuf = end.into_iter().rev().collect();
            (
                end.to_string_lossy().into_owned(),
                std::fs::read_to_string(path).unwrap(),
            )
        })
        .collect()
}

#[test]
fn a_test_goes_on_once_what_it_waits_for_is_published_and_its_instances_end_after_it() {
    let journal = Journal::new();
    let server = [
        print("server", "binds"),
        Step::Await("go"),
        Step::Value("server", BOUND, "quic://127.0.0.1:7"),
        Step::AwaitStop,
        print("server", "saving"),
    ];
    let client = [print("client", "joined"), Step::AwaitStop];
    let mut listens = spawn("server");
    if let TestCommand::SpawnInstance { spec, .. } = &mut listens {
        spec.launch_values
            .insert("net.listen".into(), "quic://127.0.0.1:0".into());
    }
    let frames = [
        vec![listens, wait("server", BOUND, 60_000)],
        vec![spawn("client"), wait("server", BOUND, 1), stop("client")],
    ];
    let plans = plans(&journal, &[], &[("server", &server[..]), ("client", &client[..])]);
    let (project, runner) = project(&[solo()], plans, &worker(&frames, true));
    let report = runner
        .run(&TestRunRequest::new(project.path()), |event| {
            if matches!(&event, TestEvent::Log { message, .. } if message == "[server] binds") {
                journal.write("value awaited");
                std::fs::write(journal.path("go"), "").unwrap();
            }
        })
        .unwrap();
    assert!(report.passed(), "{report:?}");
    assert_eq!(
        journal.lines(),
        [
            "plans opened",
            "server built with [net.listen]",
            "server started",
            "value awaited",
            "client built with []",
            "client started",
            "client stopped",
            "solo ended",
            "server stopped",
        ]
    );
    let line = |name: &str, text: &str| TestInstanceEvent::Line {
        name: name.into(),
        text: text.into(),
    };
    let told: Vec<_> = told(&journal).into_iter().map(|(events, _)| events).collect();
    assert_eq!(
        told,
        [
            vec![
                started("server", TestInstanceRole::Server),
                line("server", "binds"),
                TestInstanceEvent::Published {
                    name: "server".into(),
                    key: BOUND.into(),
                    value: "quic://127.0.0.1:7".into(),
                },
            ],
            vec![
                started("client", TestInstanceRole::Client),
                line("client", "joined"),
                TestInstanceEvent::Stopped { name: "client".into() },
            ],
        ]
    );
    let logged: Vec<&str> = report.results[0]
        .logs
        .iter()
        .map(|line| line.message.as_str())
        .collect();
    assert_eq!(
        logged,
        ["[server] binds", "[client] joined", "one", "two", "[server] saving"]
    );
    assert_eq!(
        outputs(&report),
        [
            ("instances/server/1/output.log".to_owned(), "binds\nsaving\n".to_owned()),
            ("instances/client/1/output.log".to_owned(), "joined\n".to_owned()),
        ]
    );
}

#[test]
fn an_instance_that_ends_while_the_test_uses_it_fails_it_by_name_with_its_exit_status_and_last_lines() {
    let mut server = vec![Step::Await("running")];
    server.extend((1..=22).map(|number| print("server", &format!("line {number}"))));
    server.push(Step::End(Some("server"), ENDED));
    let client = [Step::AwaitStop];
    let frames = [vec![spawn("server"), spawn("client")]];
    let (report, journal, _) = run(
        solo(),
        &[("server", &server[..]), ("client", &client[..])],
        &worker(&frames, false),
    );
    let failure = failure(&report);
    let last_lines: String = (3..=22).map(|number| format!("\n  line {number}")).collect();
    assert_eq!(failure.kind, FailureKind::Infrastructure);
    assert_eq!(failure.message, format!("{ENDED}\nits last lines:{last_lines}"));
    assert_eq!(failure.source, Some(descriptor().source));
    assert_eq!(
        journal[5..],
        ["solo canceled", "solo ended", "server stopped", "client stopped"],
        "no instance outlives a test that failed"
    );
}

#[test]
fn an_instance_that_ended_before_the_test_did_fails_a_test_that_passed() {
    let server = [
        Step::AwaitSettle,
        print("server", "out of memory"),
        Step::End(Some("server"), ENDED),
    ];
    let (report, journal, _) = run(
        solo(),
        &[("server", &server[..])],
        &worker(&[vec![spawn("server")]], true),
    );
    assert_eq!(
        failure(&report).message,
        format!("{ENDED}\nits last lines:\n  out of memory")
    );
    assert_eq!(journal[3..], ["solo ended", "server stopped"]);
}

#[test]
fn a_name_that_a_running_game_has_is_refused_and_is_free_after_a_stop() {
    let client: &[Step] = &[print("client", "joined"), Step::AwaitStop];
    let frames = [vec![spawn("client"), spawn("client")]];
    let (report, journal, _) = run(solo(), &[("client", client)], &worker(&frames, false));
    let refused = failure(&report);
    assert_eq!(refused.kind, FailureKind::Script);
    assert_eq!(
        refused.message,
        "an instance named 'client' is running; stop it before another one takes its name"
    );
    assert_eq!(
        journal,
        [
            "plans opened",
            "client built with []",
            "client started",
            "solo canceled",
            "solo ended",
            "client stopped"
        ]
    );

    let frames = [vec![spawn("client")], vec![stop("client"), spawn("client")]];
    let (report, journal, kept) = run(solo(), &[("client", client)], &worker(&frames, true));
    assert!(report.passed(), "{report:?}");
    assert_eq!(
        journal[1..],
        [
            "client built with []",
            "client started",
            "client stopped",
            "client built with []",
            "client started",
            "solo ended",
            "client stopped"
        ]
    );
    assert_eq!(
        outputs(&report),
        [
            ("instances/client/1/output.log".to_owned(), "joined\n".to_owned()),
            ("instances/client/2/output.log".to_owned(), "joined\n".to_owned()),
        ],
        "the game that joins again has a folder of its own"
    );
    let events = &told(&kept.journal)[1].0;
    assert_eq!(
        events[events.len() - 2],
        TestInstanceEvent::Stopped { name: "client".into() }
    );
    assert_eq!(events[events.len() - 1], started("client", TestInstanceRole::Client));

    for name in ["server", "bot", "client"] {
        let (report, journal, _) = run(planned("duel"), &[(name, client)], &worker(&[vec![spawn(name)]], false));
        assert_eq!(
            failure(&report).message,
            format!("an instance named '{name}' is running; stop it before another one takes its name"),
            "a game of the plan and the test's own instance have their names"
        );
        assert!(!journal.iter().any(|line| line.contains("built with [")), "{journal:?}");
    }
}

#[test]
fn a_test_runs_as_many_instances_at_one_time_as_its_options_allow() {
    const NAMES: [&str; 9] = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];
    let waits: &[Step] = &[Step::AwaitStop];
    let instances = NAMES.map(|name| (name, waits));
    let all = NAMES.map(spawn).to_vec();
    let (report, journal, _) = run(solo(), &instances, &worker(std::slice::from_ref(&all), false));
    let refused = failure(&report);
    assert_eq!(refused.kind, FailureKind::Script);
    assert_eq!(
        refused.message,
        "the instance 'i' would be one more than the 8 that max_instances lets the test run at one time; stop one \
         first or raise max_instances"
    );
    assert_eq!(journal.iter().filter(|line| line.ends_with(" started")).count(), 8);
    assert_eq!(journal.iter().filter(|line| line.ends_with(" stopped")).count(), 8);
    assert!(!journal.contains(&"i built with []".to_owned()));

    let mut raised = solo();
    raised.options.max_instances = 9;
    let (report, _, _) = run(raised, &instances, &worker(&[all], true));
    assert!(report.passed(), "{report:?}");

    let mut two = solo();
    two.options.max_instances = 2;
    let frames = [vec![spawn("a"), spawn("b"), stop("a"), spawn("c")], vec![spawn("d")]];
    let (report, journal, _) = run(two, &instances, &worker(&frames, false));
    assert!(
        failure(&report)
            .message
            .starts_with("the instance 'd' would be one more than the 2 ")
    );
    assert!(
        journal.contains(&"c started".to_owned()),
        "a stopped instance is not counted"
    );

    let mut beside_plan = planned("duel");
    beside_plan.options.max_instances = 1;
    let (report, _, _) = run(beside_plan, &instances, &worker(&[vec![spawn("a")]], true));
    assert!(report.passed(), "the games of the plan are not counted: {report:?}");
}

#[test]
fn a_value_that_is_not_published_within_the_limit_of_its_wait_fails_the_test() {
    let server: &[Step] = &[print("server", "starting"), Step::AwaitStop];
    let frames = [vec![spawn("server"), wait("server", BOUND, 150)]];
    let began = Instant::now();
    let (report, journal, kept) = run(solo(), &[("server", server)], &worker(&frames, false));
    assert!(began.elapsed() >= Duration::from_millis(150));
    assert!(began.elapsed() < RUN_LIMIT);
    let late = failure(&report);
    assert_eq!(late.kind, FailureKind::Timeout);
    assert_eq!(
        late.message,
        "the instance 'server' did not publish 'net.bound.quic' within 150 ms\nits last lines:\n  starting"
    );
    assert!(told(&kept.journal).is_empty(), "no frame ran while the test waited");
    assert_eq!(journal[3..], ["solo canceled", "solo ended", "server stopped"]);

    let mut short = solo();
    short.options.timeout_milliseconds = 200;
    let frames = [vec![spawn("server"), wait("server", BOUND, u64::MAX)]];
    let began = Instant::now();
    let (report, journal, _) = run(short, &[("server", server)], &worker(&frames, false));
    assert!(began.elapsed() >= Duration::from_millis(200));
    assert!(began.elapsed() < RUN_LIMIT);
    let late = failure(&report);
    assert_eq!(late.kind, FailureKind::Timeout);
    assert_eq!(
        late.message,
        "the instance 'server' did not publish 'net.bound.quic' before the time limit of the test\nits last \
         lines:\n  starting"
    );
    assert_eq!(journal.last().unwrap(), "server stopped");
}

#[test]
fn what_a_test_asks_of_a_game_that_does_not_run_or_is_not_its_own_fails_it() {
    let waits: &[Step] = &[Step::AwaitStop];
    for (test, commands, message) in [
        (
            solo(),
            vec![wait("ghost", BOUND, 100)],
            "no instance named 'ghost' is running, so none publishes 'net.bound.quic'",
        ),
        (
            solo(),
            vec![spawn("client"), stop("client"), wait("client", BOUND, 100)],
            "no instance named 'client' is running, so none publishes 'net.bound.quic'",
        ),
        (
            solo(),
            vec![stop("ghost")],
            "no instance named 'ghost' is running, so none can be stopped",
        ),
        (
            planned("duel"),
            vec![stop("server")],
            "'server' is a game of the plan, which ends with the test; a test stops an instance it started",
        ),
        (solo(), vec![spawn("ghost")], "the project has no game for 'ghost'"),
    ] {
        let (report, journal, _) = run(test, &[("client", waits)], &worker(&[commands], false));
        assert_eq!(failure(&report).message, message);
        assert!(journal.iter().filter(|line| line.ends_with(" started")).count() <= 1);
        assert!(journal.iter().any(|line| line.ends_with(" canceled")), "{journal:?}");
    }
}

#[test]
fn a_test_is_told_of_the_games_of_its_plan_and_can_wait_for_what_they_publish() {
    let journal = Journal::new();
    let steps = [
        Step::Publish,
        Step::Await("told"),
        Step::Value("server", BOUND, "quic://127.0.0.1:9"),
    ];
    let frames = [vec![], vec![wait("server", BOUND, 60_000)]];
    let (project, runner) = project(&[planned("duel")], plans(&journal, &steps, &[]), &worker(&frames, true));
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    assert!(report.passed(), "{report:?}");
    let told = told(&journal);
    assert_eq!(
        told[0].0,
        [
            started("server", TestInstanceRole::Server),
            started("bot", TestInstanceRole::Client)
        ]
    );
    assert!(told.iter().any(|(events, _)| {
        events.contains(&TestInstanceEvent::Published {
            name: "server".into(),
            key: BOUND.into(),
            value: "quic://127.0.0.1:9".into(),
        })
    }));
    assert!(
        report.results[0].artifacts.is_empty(),
        "a game of the plan has no folder"
    );
}

#[test]
fn the_build_of_an_instance_is_left_out_of_the_limit_of_its_test() {
    let journal = Journal::new();
    let waits: &[Step] = &[Step::AwaitStop];
    let mut plans = plans(&journal, &[], &[("client", waits)]);
    plans.instance_build = Duration::from_millis(300);
    let frames = [vec![spawn("client")], vec![]];
    let (project, runner) = project(&[solo()], plans, &worker(&frames, true));
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    assert!(report.passed(), "{report:?}");
    let told = told(&journal);
    assert_eq!(told[0].0, [started("client", TestInstanceRole::Client)]);
    assert!((300..60_000).contains(&told[0].1), "{}", told[0].1);
    assert_eq!(told[1], (Vec::new(), 0), "a frame without news is an advance alone");
}

#[test]
fn a_canceled_run_ends_the_instances_of_its_test() {
    let journal = Journal::new();
    let server: &[Step] = &[Step::Await("running"), print("server", "listens")];
    let frames = [vec![spawn("server")]];
    let plans = plans(&journal, &[], &[("server", server)]);
    let (project, runner) = project(&[solo()], plans, &worker(&frames, false));
    let mut run_id = String::new();
    let report = runner
        .run(&TestRunRequest::new(project.path()), |event| match event {
            TestEvent::RunStarted { run_id: id } => run_id = id,
            TestEvent::Log { message, .. } if message == "[server] listens" => assert!(runner.cancel(&run_id)),
            _ => {}
        })
        .unwrap();
    assert_eq!(report.status(), TestStatus::Canceled, "{report:?}");
    assert_eq!(
        journal.lines()[1..],
        [
            "server built with []",
            "server started",
            "solo canceled",
            "solo ended",
            "server stopped"
        ]
    );
}

#[test]
fn two_runs_of_a_test_at_once_have_instances_and_folders_of_their_own() {
    let journal = Journal::new();
    let server: &[Step] = &[
        Step::Value("server", BOUND, "quic://127.0.0.1:7"),
        print("server", "bound"),
        Step::AwaitStop,
    ];
    let frames = [vec![spawn("server"), wait("server", BOUND, 60_000)]];
    let plans = plans(&journal, &[], &[("server", server)]);
    let (project, runner) = project(&[solo()], plans, &worker(&frames, true));
    let request = TestRunRequest::new(project.path());
    let reports = std::thread::scope(|scope| {
        let runs = [(); 2].map(|()| scope.spawn(|| runner.run(&request, |_| {}).unwrap()));
        runs.map(|run| run.join().unwrap())
    });
    for report in &reports {
        assert!(report.passed(), "{report:?}");
        assert_eq!(
            outputs(report),
            [("instances/server/1/output.log".to_owned(), "bound\n".to_owned())]
        );
    }
    assert_ne!(reports[0].results[0].artifacts, reports[1].results[0].artifacts);
    let count = |line: &str| journal.lines().iter().filter(|written| *written == line).count();
    assert_eq!((count("server started"), count("server stopped")), (2, 2));
}

#[test]
fn a_runner_that_builds_no_games_refuses_an_instance_by_name() {
    let canceled = std::sync::atomic::AtomicBool::new(false);
    let refused = UnavailablePlans
        .build_instance(&TestInstanceSpec::server("server"), &canceled)
        .err()
        .unwrap();
    assert_eq!(refused.kind, FailureKind::Capability);
    assert_eq!(
        refused.message,
        "the instance 'server' requires acacia-test-runner built with the `build` feature and a runner from \
         `TestRunner::new`"
    );
}
