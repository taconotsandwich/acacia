//! Scripts stand in for the games: each instance of a plan runs one of its own,
//! in a folder that all of them share. The script of a web instance is the
//! program that opens its page, or its headless browser.

use std::{
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    sync::{Mutex, MutexGuard, atomic::Ordering},
};

use acacia_process_supervisor::process_is_running;

use super::*;
use crate::run::{
    plan::tests::plan,
    tests::{lock_script_spawn_test, page_launch_values, wait_until, write_unix_script},
};

mod companions;
mod pages;

const SERVER: &str = "name = 'server'\nrole = 'server'";
const CLIENT: &str = "name = 'client'\nlaunch = { 'net.connect' = '{server:net.bound.quic}' }";
const PUBLISH: &str = "echo 'acacia:published net.bound.quic=quic://127.0.0.1:7777'";
const SLEEP: &str = "exec sleep 60";
const BROWSER: &str = "name = 'browser'\ntarget = 'web'";
/// A browser that opens a page and returns.
const OPENS: &str = "exit 0";
/// What the server of the pages answers.
const PAGE: &str = "the page of the game";
/// Stands in for the headless browser: runs the script of the instance whose
/// page it is to open.
const CHROME: &str = "cd \"$(dirname \"$0\")\"\nfor address; do :; done\nname=${address#*instance.name=}\n\
                      exec \"./${name%%&*}.sh\" \"$@\"";

/// How long a run may take before it is cancelled, so that no test hangs.
const RUN_LIMIT: Duration = Duration::from_secs(45);

/// Cancels a run once it goes, so that a failed assertion beside the run ends
/// it as well.
struct CancelsOnDrop<'a>(&'a AtomicBool);

impl Drop for CancelsOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

struct Games {
    directory: tempfile::TempDir,
    server_shutdown: Duration,
    /// The address of every page that was opened, and what it answered then.
    opened: Mutex<Vec<(String, String)>>,
    _guard: MutexGuard<'static, ()>,
}

struct Finished {
    outcome: Result<(), RunError>,
    stdout: String,
    stderr: String,
}

impl Games {
    fn new() -> Self {
        let _guard = lock_script_spawn_test();
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("bundle")).unwrap();
        std::fs::write(directory.path().join("bundle/index.html"), PAGE).unwrap();
        write_unix_script(directory.path(), "chrome", CHROME);
        Self {
            directory,
            server_shutdown: RUN_LIMIT,
            opened: Mutex::default(),
            _guard,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    /// Open the page at `address` with the script of its instance, which gets
    /// the address as a browser does.
    fn open(&self, address: &str) -> Result<PageOpener, RunError> {
        self.opened
            .lock()
            .unwrap()
            .push((address.to_owned(), get(address).unwrap_or_default()));
        let script = format!("{}.sh", page_launch_values(address)["instance.name"]);
        let mut command = Command::new(self.path(&script));
        PageOpener::start(command.arg(address).current_dir(self.directory.path()))
    }

    /// The addresses of the pages that were opened, in order.
    fn opened(&self) -> Vec<String> {
        let opened = self.opened.lock().unwrap();
        opened.iter().map(|(address, _)| address.clone()).collect()
    }

    /// Assert that these instances had their page opened in a window, in this
    /// order, that it was served then, and that its server is gone.
    fn assert_pages_were_served(&self, names: &[&str]) {
        let opened = self.opened.lock().unwrap();
        let opened_names: Vec<String> = opened
            .iter()
            .map(|(address, _)| page_launch_values(address)["instance.name"].clone())
            .collect();
        assert_eq!(opened_names, names);
        for (address, answer) in opened.iter() {
            assert!(is_page(answer), "{answer}");
            assert!(get(address).is_err());
        }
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
            .map(|(instance, (_, script))| {
                let script = write_unix_script(self.directory.path(), &format!("{}.sh", instance.name()), script);
                let product = if is_web(instance) { self.path("bundle") } else { script };
                InstanceLaunch { instance, product }
            })
            .collect();
        let cancellation = AtomicBool::new(false);
        let ended = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                let _cancels = CancelsOnDrop(&cancellation);
                let limit = Instant::now() + RUN_LIMIT;
                while !ended.load(Ordering::Acquire) && Instant::now() < limit {
                    if cancel() {
                        cancellation.store(true, Ordering::Release);
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            });
            let open_page = |address: &str| self.open(address);
            let outcome = supervise(
                &launches,
                &open_page,
                Some(&self.path("chrome")),
                smoke,
                &cancellation,
                self.server_shutdown,
                output,
            );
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

/// The answer of the page at `address`.
fn get(address: &str) -> io::Result<String> {
    request("GET", address, "")
}

/// Whether `answer` is the page of the game with the script that reads its
/// console.
fn is_page(answer: &str) -> bool {
    answer.ends_with(&format!("{PAGE}{}", PageConsole::SCRIPT_TAG))
}

fn request(method: &str, address: &str, body: &str) -> io::Result<String> {
    let (host, path) = address
        .strip_prefix("http://")
        .and_then(|address| address.split_once('/'))
        .expect("the address of a page");
    let mut server = TcpStream::connect(host)?;
    write!(
        server,
        "{method} /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )?;
    let mut answer = String::new();
    server.read_to_string(&mut answer)?;
    Ok(answer)
}

/// An output nothing can be written to.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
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
fn a_headless_client_starts_with_its_view_and_is_asked_to_end() {
    let games = Games::new();
    let bot = format!(
        "printf %s \"$ACACIA_INSTANCE_VIEW\" > view\n\
         trap 'echo leaving; sleep 0.3; touch left; exit 0' TERM\n{}while :; do sleep 0.05; done",
        running_as("bot")
    );
    let finished = games.run_until(&[("name = 'bot'\nview = 'headless'", &bot)], None, || {
        games.path("bot.pid").exists()
    });
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    assert_eq!(games.read("view"), "headless");
    assert_eq!(finished.stdout, "[bot] leaving\n");
    assert!(games.path("left").exists());
    games.assert_gone(&["bot"]);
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
        product: write_unix_script(games.directory.path(), "solo.sh", "touch started"),
    }];
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let output = Output {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let open_page = |address: &str| games.open(address);
    let cancelled = AtomicBool::new(true);
    let outcome = supervise(&launches, &open_page, None, None, &cancelled, RUN_LIMIT, output);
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
    let RunError::PlanSmokeNotRunning { waiting, failed, exits } = &error else {
        panic!("{error}");
    };
    assert!(failed.is_empty());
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
    let RunError::PlanSmokeNotRunning { waiting, failed, exits } = &error else {
        panic!("{error}");
    };
    assert!(waiting.is_empty() && failed.is_empty());
    assert_eq!(exit_codes(exits), [("solo", Some(0))]);
    assert!(started.elapsed() < RUN_LIMIT);
}

#[test]
fn an_instance_that_cannot_be_started_stops_the_ones_that_run_and_the_server_of_the_pages() {
    let games = Games::new();
    let plan = plan(&[SERVER, BROWSER, CLIENT]);
    let server = format!("{}{PUBLISH}\n{SLEEP}", running_as("server"));
    write_unix_script(games.directory.path(), "browser.sh", OPENS);
    let missing = games.path("missing");
    let products = [
        write_unix_script(games.directory.path(), "server.sh", &server),
        games.path("bundle"),
        missing.clone(),
    ];
    let launches: Vec<InstanceLaunch> = plan
        .instances()
        .iter()
        .zip(products)
        .map(|(instance, product)| InstanceLaunch { instance, product })
        .collect();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let output = Output {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let open_page = |address: &str| games.open(address);
    let running = AtomicBool::new(false);
    let error = supervise(&launches, &open_page, None, None, &running, RUN_LIMIT, output).unwrap_err();
    let RunError::PlanInstanceSpawn { instance, path, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!((instance.as_str(), path), ("client", &missing));
    games.assert_gone(&["server"]);
    games.assert_pages_were_served(&["browser"]);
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

#[test]
fn a_server_knows_the_origin_of_the_pages_and_a_page_opens_with_the_values_it_waited_for() {
    let games = Games::new();
    let bound = "ws://127.0.0.1:7777/a?b=c&d=e+f%20g h\u{e9}";
    let server = format!("{SERVER}\nlaunch = {{ 'net.ws.origins' = '{{session:web.origin}}' }}");
    let script = format!(
        "printf %s \"$ACACIA_NET_WS_ORIGINS\" > origins\n{}echo 'acacia:published net.bound.ws={bound}'\n{SLEEP}",
        running_as("server")
    );
    let browser = format!("{BROWSER}\nlaunch = {{ 'net.connect' = '{{server:net.bound.ws}}', 'game.key' = 'k=1&2' }}");
    let prints = "echo \"$1\"\necho \"$1\" >&2\ntest -e server.pid && touch opened";
    let finished = games.run_until(&[(&browser, prints), (&server, &script)], None, || {
        games.path("opened").exists()
    });
    assert!(
        matches!(finished.outcome, Err(RunError::Interrupted)),
        "{:?}",
        finished.outcome
    );
    games.assert_pages_were_served(&["browser"]);
    let address = &games.opened()[0];
    let origin = games.read("origins");
    let port = origin.strip_prefix("http://127.0.0.1:").unwrap();
    assert!(port.parse::<u16>().is_ok(), "{origin}");
    assert!(address.starts_with(&format!("{origin}/?")), "{address}");
    let expected = [
        ("game.key", "k=1&2"),
        ("instance.name", "browser"),
        ("instance.view", "window"),
        ("net.connect", bound),
    ];
    assert_eq!(
        page_launch_values(address),
        expected.map(|(key, value)| (key.to_owned(), value.to_owned())).into()
    );
    assert_eq!(finished.stdout, "[server] published net.bound.ws\n");
    assert_eq!(
        finished.stderr,
        "[browser] waits for 'net.bound.ws' of 'server'\n[browser] opened in the browser\n"
    );
    games.assert_gone(&["server"]);
}

#[test]
fn a_plan_of_pages_alone_runs_until_it_is_cancelled() {
    let games = Games::new();
    let opened_at = Mutex::new(None);
    let single = |name: &str| format!("name = '{name}'\ntarget = 'web'");
    let finished = games.run_until(&[(&single("one"), OPENS), (&single("two"), OPENS)], None, || {
        games.opened().len() == 2
            && opened_at.lock().unwrap().get_or_insert_with(Instant::now).elapsed() >= 5 * CANCELLATION_POLL
    });
    assert!(
        matches!(finished.outcome, Err(RunError::Interrupted)),
        "{:?}",
        finished.outcome
    );
    games.assert_pages_were_served(&["one", "two"]);
    assert_eq!(
        finished.stderr,
        "[one] opened in the browser\n[two] opened in the browser\n"
    );
}

#[test]
fn a_plan_ends_with_its_native_instances_while_a_page_is_open() {
    for (status, failed) in [(0, vec![]), (6, vec![("one", Some(6))])] {
        let games = Games::new();
        let started = Instant::now();
        let finished = games.run(
            &[
                (BROWSER, "touch opened"),
                ("name = 'one'", &format!("{}exit {status}", after("opened"))),
                ("name = 'two'", &format!("{}exit 0", after("opened"))),
            ],
            None,
        );
        match finished.outcome {
            Ok(()) => assert!(failed.is_empty()),
            Err(RunError::PlanNonZeroExits { exits }) => assert_eq!(exit_codes(&exits), failed),
            Err(error) => panic!("{error}"),
        }
        assert!(started.elapsed() < RUN_LIMIT);
        games.assert_pages_were_served(&["browser"]);
    }
}

#[test]
fn the_exit_of_an_essential_instance_ends_a_plan_with_an_open_page() {
    let games = Games::new();
    let started = Instant::now();
    let finished = games.run(
        &[
            (BROWSER, "touch opened"),
            (&format!("{SERVER}\nessential = true"), &after("opened")),
            ("name = 'player'", &format!("{}{SLEEP}", running_as("player"))),
        ],
        None,
    );
    finished.outcome.unwrap();
    assert!(started.elapsed() < RUN_LIMIT);
    games.assert_pages_were_served(&["browser"]);
}

#[test]
fn an_exit_before_the_value_a_page_waits_for_ends_the_plan() {
    let games = Games::new();
    let browser = format!("{BROWSER}\nlaunch = {{ 'net.connect' = '{{server:net.bound.ws}}' }}");
    let finished = games.run(&[(&browser, OPENS), (SERVER, "exit 5")], None);
    assert_eq!(
        finished.outcome.unwrap_err().to_string(),
        "'server' ended with exit status: 5 before it published 'net.bound.ws', which instance 'browser' waits for"
    );
    games.assert_pages_were_served(&[]);
}

#[test]
fn a_smoke_run_counts_a_page_as_running_once_it_was_opened() {
    let smoke = Duration::from_secs(1);
    let waits = format!("{BROWSER}\nlaunch = {{ 'net.connect' = '{{server:net.bound.quic}}' }}");
    for (instances, opened, passes) in [
        (vec![(BROWSER, OPENS)], &["browser"][..], true),
        (vec![(waits.as_str(), OPENS), (SERVER, SLEEP)], &[], false),
    ] {
        let games = Games::new();
        let started = Instant::now();
        let finished = games.run(&instances, Some(smoke));
        assert!(started.elapsed() >= smoke);
        assert!(started.elapsed() < RUN_LIMIT);
        match finished.outcome {
            Ok(()) => assert!(passes),
            Err(RunError::PlanSmokeNotRunning { waiting, failed, exits }) => {
                assert!(!passes && failed.is_empty() && exits.is_empty());
                assert_eq!(waiting, ["browser"]);
            }
            Err(error) => panic!("{error}"),
        }
        games.assert_pages_were_served(opened);
    }
}

#[test]
fn a_browser_that_stays_in_the_foreground_neither_holds_up_the_run_nor_ends_with_it() {
    let browser = format!("{}{}touch outlived", running_as("browser"), after("closed"));
    for cancelled in [false, true] {
        let games = Games::new();
        let solo = if cancelled {
            SLEEP.to_owned()
        } else {
            format!("{}echo done", after("browser.pid"))
        };
        let started = Instant::now();
        let finished = games.run_until(&[(BROWSER, &browser), ("name = 'solo'", &solo)], None, || {
            cancelled && games.path("browser.pid").exists()
        });
        assert!(started.elapsed() < RUN_LIMIT);
        if cancelled {
            assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
        } else {
            finished.outcome.unwrap();
            assert_eq!(finished.stdout, "[solo] done\n");
        }
        games.assert_pages_were_served(&["browser"]);
        assert!(!games.path("outlived").exists());
        std::fs::write(games.path("closed"), "").unwrap();
        wait_until(|| games.path("outlived").exists());
    }
}

#[test]
fn a_page_that_could_not_be_opened_ends_the_run_with_the_name_of_its_instance() {
    let games = Games::new();
    let browser = format!("{BROWSER}\nlaunch = {{ 'net.connect' = '{{server:net.bound.quic}}' }}");
    let server = format!("{}{PUBLISH}\n{SLEEP}", running_as("server"));
    let started = Instant::now();
    let finished = games.run(
        &[(&browser, "echo \"$1\" >&2\nexit 3"), (SERVER, &server)],
        Some(RUN_LIMIT),
    );
    assert!(started.elapsed() < RUN_LIMIT);
    let error = finished.outcome.unwrap_err();
    let RunError::PlanPageNotOpened { instance, source } = &error else {
        panic!("{error}");
    };
    assert_eq!(instance, "browser");
    assert!(
        matches!(&**source, RunError::BrowserNonZeroExit { status } if status.code() == Some(3)),
        "{source}"
    );
    assert_eq!(
        error.to_string(),
        format!("failed to open the page of instance 'browser': {source}")
    );
    for shown in [&error.to_string(), &finished.stdout, &finished.stderr] {
        assert!(!shown.contains("7777"), "{shown}");
    }
    games.assert_gone(&["server"]);
    games.assert_pages_were_served(&["browser"]);
}

#[test]
fn a_host_that_cannot_open_a_page_ends_the_run_with_the_name_of_its_instance() {
    let games = Games::new();
    let plan = plan(&[BROWSER]);
    let launches = [InstanceLaunch {
        instance: &plan.instances()[0],
        product: games.path("bundle"),
    }];
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let output = Output {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let open_page = |_: &str| Err(RunError::UnsupportedBrowserHostOs { os: "none".into() });
    let running = AtomicBool::new(false);
    let error = supervise(&launches, &open_page, None, None, &running, RUN_LIMIT, output).unwrap_err();
    assert!(
        matches!(&error, RunError::PlanPageNotOpened { instance, source }
            if instance == "browser" && matches!(**source, RunError::UnsupportedBrowserHostOs { .. })),
        "{error}"
    );
    assert!(stderr.is_empty());
}
