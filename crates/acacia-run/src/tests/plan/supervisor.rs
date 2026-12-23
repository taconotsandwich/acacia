//! Scripts stand in for the games: each instance of a plan runs one of its own,
//! in a folder that all of them share.

use std::{
    path::PathBuf,
    sync::{MutexGuard, atomic::Ordering},
};

use acacia_process_supervisor::process_is_running;

use super::*;
use crate::run::{
    plan::tests::plan,
    tests::{lock_script_spawn_test, wait_until, write_unix_script},
};

const SERVER: &str = "name = 'server'\nrole = 'server'";
const CLIENT: &str = "name = 'client'\nlaunch = { 'net.connect' = '{server:net.bound.quic}' }";
const PUBLISH: &str = "echo 'acacia:published net.bound.quic=quic://127.0.0.1:7777'";
const SLEEP: &str = "exec sleep 60";

/// How long a run may take before it is cancelled, so that no test hangs.
const RUN_LIMIT: Duration = Duration::from_secs(45);

struct Games {
    directory: tempfile::TempDir,
    server_shutdown: Duration,
    _guard: MutexGuard<'static, ()>,
}

struct Finished {
    outcome: Result<(), RunError>,
    stdout: String,
    stderr: String,
}

impl Games {
    fn new() -> Self {
        Self {
            _guard: lock_script_spawn_test(),
            directory: tempfile::tempdir().unwrap(),
            server_shutdown: RUN_LIMIT,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    fn run(&self, instances: &[(&str, &str)], smoke: Option<Duration>) -> Finished {
        self.run_until(instances, smoke, || false)
    }

    /// Run a plan of these instances, each a table and a script, and cancel it
    /// once `cancel` says so.
    fn run_until(
        &self,
        instances: &[(&str, &str)],
        smoke: Option<Duration>,
        cancel: impl Fn() -> bool + Sync,
    ) -> Finished {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let output = Output {
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        let outcome = self.supervise(instances, smoke, cancel, output);
        Finished {
            outcome,
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
        }
    }

    fn supervise(
        &self,
        instances: &[(&str, &str)],
        smoke: Option<Duration>,
        cancel: impl Fn() -> bool + Sync,
        output: Output<'_>,
    ) -> Result<(), RunError> {
        let tables: Vec<&str> = instances.iter().map(|(table, _)| *table).collect();
        let plan = plan(&tables);
        let launches: Vec<InstanceLaunch> = plan
            .instances()
            .iter()
            .zip(instances)
            .map(|(instance, (_, script))| InstanceLaunch {
                instance,
                executable: write_unix_script(self.directory.path(), &format!("{}.sh", instance.name()), script),
            })
            .collect();
        let cancellation = AtomicBool::new(false);
        let ended = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                let limit = Instant::now() + RUN_LIMIT;
                while !ended.load(Ordering::Acquire) {
                    if cancel() || Instant::now() >= limit {
                        cancellation.store(true, Ordering::Release);
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            });
            let outcome = supervise(&launches, smoke, &cancellation, self.server_shutdown, output);
            ended.store(true, Ordering::Release);
            outcome
        })
    }

    /// Assert that no process that called [`running_as`] with a name runs.
    fn assert_gone(&self, names: &[&str]) {
        for name in names {
            let pid = self.read(&format!("{name}.pid")).trim().parse().unwrap();
            wait_until(|| !process_is_running(pid).unwrap());
        }
    }
}

/// The part of a script that leaves its process id in `<name>.pid`.
fn running_as(name: &str) -> String {
    format!("echo $$ > {name}.part\nmv {name}.part {name}.pid\n")
}

/// The part of a script that waits for `file`.
fn after(file: &str) -> String {
    format!("while [ ! -e {file} ]; do sleep 0.02; done\n")
}

fn exit_codes(exits: &[InstanceExit]) -> Vec<(&str, Option<i32>)> {
    exits
        .iter()
        .map(|exit| (exit.instance.as_str(), exit.status.code()))
        .collect()
}

#[test]
fn an_instance_starts_with_the_values_it_waited_for() {
    let games = Games::new();
    let finished = games.run(
        &[
            (
                &format!("{CLIENT}\nessential = true"),
                "printf %s \"$ACACIA_NET_CONNECT\" > connect\ntest -e server-started",
            ),
            (SERVER, &format!("touch server-started\n{PUBLISH}\n{SLEEP}")),
        ],
        None,
    );
    finished.outcome.unwrap();
    assert_eq!(games.read("connect"), "quic://127.0.0.1:7777");
    assert_eq!(finished.stdout, "[server] published net.bound.quic\n");
    assert_eq!(
        finished.stderr,
        "[client] waits for 'net.bound.quic' of 'server'\n[client] ended with exit status: 0\n"
    );
}

#[test]
fn instances_that_wait_for_nothing_run_together() {
    let games = Games::new();
    let finished = games.run(
        &[
            ("name = 'one'", &format!("touch one\n{}", after("two"))),
            ("name = 'two'", &format!("touch two\n{}", after("one"))),
        ],
        None,
    );
    finished.outcome.unwrap();
}

#[test]
fn a_waiting_instance_says_once_what_it_waits_for() {
    let games = Games::new();
    let client = "name = 'client'\nessential = true\n\
                  launch = { 'net.connect' = '{server:net.bound.quic}', 'net.quic.trust' = '{server:net.quic.pin}' }";
    let finished = games.run(
        &[
            (
                SERVER,
                &format!("{PUBLISH}\nsleep 0.4\necho 'acacia:published net.quic.pin=secret'\n{SLEEP}"),
            ),
            ("name = 'other'", "exit 0"),
            (client, "exit 0"),
        ],
        None,
    );
    finished.outcome.unwrap();
    assert_eq!(finished.stderr.matches("waits for").count(), 1, "{}", finished.stderr);
    assert!(
        finished
            .stderr
            .starts_with("[client] waits for 'net.bound.quic' of 'server', 'net.quic.pin' of 'server'\n"),
        "{}",
        finished.stderr
    );
    assert_eq!(
        finished.stdout,
        "[server] published net.bound.quic\n[server] published net.quic.pin\n"
    );
}

/// The variables are inherited, so this process has to start with them: the
/// test runs itself again.
#[test]
fn launch_values_replace_inherited_variables_and_leave_the_others() {
    const PROBE: &str = "ACACIA_TEST_PLAN_ENVIRONMENT_PROBE";
    let games = Games::new();
    if std::env::var_os(PROBE).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("run::plan::supervisor::tests::launch_values_replace_inherited_variables_and_leave_the_others")
            .env(PROBE, "1")
            .env("ACACIA_NET_LISTEN", "inherited")
            .env("ACACIA_NET_QUIC_TRUST", "inherited")
            .env("PLAN_TEST_VARIABLE", "inherited")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && text.contains("1 passed"), "{text}");
        return;
    }
    let server = format!("{SERVER}\nworld = 'assets/worlds/arena.acacia'\nlaunch = {{ 'net.listen' = 'planned' }}");
    games
        .run(&[(&server, "env > environment\necho $# > arguments")], None)
        .outcome
        .unwrap();
    let environment = games.read("environment");
    for expected in [
        "ACACIA_NET_LISTEN=planned",
        "ACACIA_NET_QUIC_TRUST=inherited",
        "PLAN_TEST_VARIABLE=inherited",
        "ACACIA_WORLD_STARTUP=assets/worlds/arena.acacia",
        "ACACIA_INSTANCE_NAME=server",
        "ACACIA_INSTANCE_VIEW=headless",
    ] {
        assert!(
            environment.lines().any(|line| line == expected),
            "{expected}\n{environment}"
        );
    }
    assert_eq!(games.read("arguments"), "0\n");
}

#[test]
fn every_line_is_shown_whole_on_its_own_stream_after_the_name_of_its_instance() {
    let games = Games::new();
    let script = "printf 'one\\r\\n\\nwh'\nsleep 0.3\nprintf 'ole\\n\\377\\npartial'\n\
                  printf 'three\\nacacia:published net.pin=secret\\n' >&2";
    let finished = games.run(&[("name = 'solo'", script)], None);
    finished.outcome.unwrap();
    assert_eq!(
        finished.stdout,
        "[solo] one\n[solo] \n[solo] whole\n[solo] \u{fffd}\n[solo] partial\n"
    );
    assert_eq!(
        finished.stderr,
        "[solo] three\n[solo] published net.pin\n[solo] ended with exit status: 0\n"
    );
}

#[test]
fn more_lines_than_the_queue_holds_are_shown_in_order() {
    let games = Games::new();
    let count = LINE_QUEUE * 3;
    let finished = games.run(&[("name = 'solo'", &format!("seq 1 {count}"))], None);
    finished.outcome.unwrap();
    let expected: String = (1..=count).map(|line| format!("[solo] {line}\n")).collect();
    assert!(finished.stdout == expected, "{} bytes", finished.stdout.len());
}

#[test]
fn the_exit_of_an_essential_instance_ends_the_plan_whatever_its_status() {
    for (status, failed) in [(0, vec![]), (6, vec![("server", Some(6))])] {
        let games = Games::new();
        let finished = games.run(
            &[
                (
                    &format!("{SERVER}\nessential = true"),
                    &format!("{}exit {status}", after("player.pid")),
                ),
                ("name = 'player'", &format!("{}{SLEEP}", running_as("player"))),
            ],
            None,
        );
        match finished.outcome {
            Ok(()) => assert!(failed.is_empty()),
            Err(RunError::PlanNonZeroExits { exits }) => assert_eq!(exit_codes(&exits), failed),
            Err(error) => panic!("{error}"),
        }
        games.assert_gone(&["player"]);
    }
}

#[test]
fn any_other_exit_leaves_the_rest_running_and_every_failure_is_named_at_the_end() {
    let games = Games::new();
    let finished = games.run(
        &[
            ("name = 'one'", "exit 3"),
            ("name = 'two'", "sleep 0.5\ntouch two-finished\nexit 4"),
            ("name = 'three'", "exit 0"),
        ],
        None,
    );
    let error = finished.outcome.unwrap_err();
    let RunError::PlanNonZeroExits { exits } = &error else {
        panic!("{error}");
    };
    assert_eq!(exit_codes(exits), [("one", Some(3)), ("two", Some(4))]);
    assert_eq!(
        error.to_string(),
        "instances of the plan failed: 'one' ended with exit status: 3, 'two' ended with exit status: 4"
    );
    assert!(games.path("two-finished").exists());
}

#[test]
fn an_exit_before_the_value_another_waits_for_ends_the_plan() {
    for essential in [false, true] {
        let games = Games::new();
        let finished = games.run(
            &[
                (
                    &format!("{SERVER}\nessential = {essential}"),
                    &format!("{}exit 5", after("other.pid")),
                ),
                (CLIENT, "touch client-started"),
                ("name = 'other'", &format!("{}{SLEEP}", running_as("other"))),
            ],
            None,
        );
        let error = finished.outcome.unwrap_err();
        assert!(matches!(error, RunError::PlanValueNeverPublished { .. }), "{error}");
        assert_eq!(
            error.to_string(),
            "'server' ended with exit status: 5 before it published 'net.bound.quic', \
             which instance 'client' waits for"
        );
        assert!(!games.path("client-started").exists());
        games.assert_gone(&["other"]);
    }
}

#[test]
fn a_value_published_right_before_the_exit_still_starts_the_instance_that_waits() {
    let games = Games::new();
    let finished = games.run(&[(SERVER, PUBLISH), (CLIENT, "touch client-started")], None);
    finished.outcome.unwrap();
    assert!(games.path("client-started").exists());
}

#[test]
fn a_cancelled_plan_asks_its_servers_to_end_and_terminates_its_players() {
    let games = Games::new();
    let looping = "while :; do sleep 0.05; done";
    let server = format!(
        "trap 'echo saving; sleep 0.3; touch saved; exit 0' TERM\n{}{looping}",
        running_as("server")
    );
    let player = format!("trap 'touch player-asked' TERM\n{}{looping}", running_as("player"));
    let started = Instant::now();
    let finished = games.run_until(&[(SERVER, &server), ("name = 'player'", &player)], None, || {
        games.path("server.pid").exists() && games.path("player.pid").exists()
    });
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    assert!(started.elapsed() < RUN_LIMIT);
    assert_eq!(finished.stdout, "[server] saving\n");
    assert!(games.path("saved").exists());
    assert!(!games.path("player-asked").exists());
    games.assert_gone(&["server", "player"]);
}

#[test]
fn a_server_that_does_not_end_when_asked_is_terminated() {
    let mut games = Games::new();
    games.server_shutdown = Duration::from_millis(200);
    let server = format!("trap '' TERM\n{}while :; do sleep 0.05; done", running_as("server"));
    let started = Instant::now();
    let finished = games.run_until(&[(SERVER, &server)], None, || games.path("server.pid").exists());
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    assert!(started.elapsed() >= games.server_shutdown);
    assert!(started.elapsed() < RUN_LIMIT);
    games.assert_gone(&["server"]);
}

#[test]
fn a_plan_cancelled_before_it_starts_runs_nothing() {
    let games = Games::new();
    let plan = plan(&["name = 'solo'"]);
    let launches = [InstanceLaunch {
        instance: &plan.instances()[0],
        executable: write_unix_script(games.directory.path(), "solo.sh", "touch started"),
    }];
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let output = Output {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let outcome = supervise(&launches, None, &AtomicBool::new(true), RUN_LIMIT, output);
    assert!(matches!(outcome, Err(RunError::Interrupted)));
    assert!(!games.path("started").exists());
}

#[test]
fn a_smoke_run_passes_when_every_instance_still_runs_at_its_end() {
    let games = Games::new();
    let smoke = Duration::from_secs(1);
    let started = Instant::now();
    let finished = games.run(
        &[
            (SERVER, &format!("{}{PUBLISH}\n{SLEEP}", running_as("server"))),
            (CLIENT, &format!("{}{SLEEP}", running_as("client"))),
        ],
        Some(smoke),
    );
    finished.outcome.unwrap();
    assert!(started.elapsed() >= smoke);
    assert!(started.elapsed() < RUN_LIMIT);
    games.assert_gone(&["server", "client"]);
}

#[test]
fn a_smoke_run_names_what_waits_and_what_has_exited_at_its_end() {
    let games = Games::new();
    let smoke = Duration::from_secs(1);
    let started = Instant::now();
    let finished = games.run(
        &[
            (SERVER, &format!("{}{SLEEP}", running_as("server"))),
            (CLIENT, "touch client-started"),
            ("name = 'other'", "exit 0"),
        ],
        Some(smoke),
    );
    let error = finished.outcome.unwrap_err();
    let RunError::PlanSmokeNotRunning { waiting, exits } = &error else {
        panic!("{error}");
    };
    assert_eq!(waiting, &["client"]);
    assert_eq!(exit_codes(exits), [("other", Some(0))]);
    assert_eq!(
        error.to_string(),
        "not every instance of the plan ran for the smoke duration: 'client' never started, \
         'other' ended with exit status: 0"
    );
    assert!(started.elapsed() >= smoke);
    assert!(!games.path("client-started").exists());
    games.assert_gone(&["server"]);
}

#[test]
fn a_smoke_run_fails_at_once_when_its_plan_ends() {
    let games = Games::new();
    let started = Instant::now();
    let finished = games.run(&[("name = 'solo'", "exit 0")], Some(RUN_LIMIT));
    let error = finished.outcome.unwrap_err();
    let RunError::PlanSmokeNotRunning { waiting, exits } = &error else {
        panic!("{error}");
    };
    assert!(waiting.is_empty());
    assert_eq!(exit_codes(exits), [("solo", Some(0))]);
    assert!(started.elapsed() < RUN_LIMIT);
}

#[test]
fn an_instance_that_cannot_be_started_stops_the_ones_that_run() {
    let games = Games::new();
    let plan = plan(&[SERVER, CLIENT]);
    let server = format!("{}{PUBLISH}\n{SLEEP}", running_as("server"));
    let missing = games.path("missing");
    let launches = [
        InstanceLaunch {
            instance: &plan.instances()[0],
            executable: write_unix_script(games.directory.path(), "server.sh", &server),
        },
        InstanceLaunch {
            instance: &plan.instances()[1],
            executable: missing.clone(),
        },
    ];
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let output = Output {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let error = supervise(&launches, None, &AtomicBool::new(false), RUN_LIMIT, output).unwrap_err();
    let RunError::PlanInstanceSpawn { instance, path, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!((instance.as_str(), path), ("client", &missing));
    games.assert_gone(&["server"]);
}

#[test]
fn a_descendant_ends_with_the_instance_that_started_it() {
    let games = Games::new();
    let script = "sleep 60 &\necho $! > descendant.pid\nexit 0";
    let started = Instant::now();
    games.run(&[("name = 'solo'", script)], None).outcome.unwrap();
    assert!(started.elapsed() < RUN_LIMIT);
    games.assert_gone(&["descendant"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_descendant_that_keeps_the_output_open_does_not_hold_up_the_run() {
    let games = Games::new();
    let escaped = format!("{}{SLEEP}", running_as("escaped"));
    write_unix_script(games.directory.path(), "escaped.sh", &escaped);
    let script = format!("setsid ./escaped.sh &\n{}echo done", after("escaped.pid"));
    let started = Instant::now();
    let finished = games.run(&[("name = 'solo'", &script)], None);
    let elapsed = started.elapsed();
    let killed = Command::new("kill")
        .args(["-KILL", games.read("escaped.pid").trim()])
        .status()
        .unwrap();
    finished.outcome.unwrap();
    assert!(killed.success(), "the descendant outlived its instance");
    assert!(elapsed >= OUTPUT_GRACE);
    assert!(elapsed < RUN_LIMIT);
    assert_eq!(finished.stdout, "[solo] done\n");
}

#[test]
fn output_that_cannot_be_written_ends_the_run_in_order() {
    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let games = Games::new();
    let server = format!(
        "trap 'echo saving; touch saved; exit 0' TERM\n{}echo ready\nwhile :; do sleep 0.05; done",
        running_as("server")
    );
    let output = Output {
        stdout: &mut Closed,
        stderr: &mut Vec::new(),
    };
    let outcome = games.supervise(&[(SERVER, &server)], None, || false, output);
    assert!(
        matches!(&outcome, Err(RunError::IO(error)) if error.kind() == io::ErrorKind::BrokenPipe),
        "{outcome:?}"
    );
    assert!(games.path("saved").exists());
    games.assert_gone(&["server"]);
}
