//! The web instances of a plan. A headless one runs in a script that stands in
//! for the browser, and the tests write to the console of a page the way its
//! script does.

use std::sync::{OnceLock, atomic::AtomicUsize};

use acacia_web_bundle_server::HeadlessBrowserError;

use super::*;

const HEADLESS: &str = "name = 'browser'\ntarget = 'web'\nview = 'headless'";
const LOST_LINES: &str = "[browser] wrote to its console faster than it could be shown; some lines are missing\n";

impl Games {
    /// Run a plan of these instances and `beside` next to it, which tells once
    /// whether to cancel the run.
    fn run_beside(
        &self,
        instances: &[(&str, &str)],
        smoke: Option<Duration>,
        beside: impl Fn() -> bool + Sync,
    ) -> Finished {
        let cancel = OnceLock::new();
        self.run_until(instances, smoke, || *cancel.get_or_init(&beside))
    }

    /// What the program that opens the page of `name` was given, which calls
    /// [`opening_as`], once it runs.
    fn arguments(&self, name: &str) -> Vec<String> {
        let file = format!("{name}.arguments");
        wait_until(|| self.path(&file).exists());
        self.read(&file).lines().map(str::to_owned).collect()
    }

    /// The address of the page of `name`.
    fn address(&self, name: &str) -> String {
        self.arguments(name).pop().expect("a browser is given an address")
    }
}

/// The part of the script of a page that leaves its arguments in
/// `<name>.arguments` and what is in its profile in `<name>.profile`.
fn opening_as(name: &str) -> String {
    format!(
        "for argument; do case $argument in\n\
         --user-data-dir=*) ls -A \"${{argument#*=}}\" > {name}.profile;;\nesac; done\n\
         printf '%s\\n' \"$@\" > {name}.part\nmv {name}.part {name}.arguments\n"
    )
}

/// Write lines to the console of the page at `address`, which is the one of
/// `name`. Each is a level and a message, as JSON writes them.
fn write_console(address: &str, name: &str, lines: &[(&str, &str)]) {
    let lines: Vec<String> = lines
        .iter()
        .map(|(level, message)| format!(r#"{{"level":"{level}","message":"{message}"}}"#))
        .collect();
    let (origin, _) = address.split_once("/?").expect("a page has a query");
    let url = format!("{origin}/__acacia/console/{name}");
    let answer = request("POST", &url, &format!("[{}]", lines.join(","))).unwrap();
    assert!(answer.starts_with("HTTP/1.1 204 "), "{answer}");
}

fn exit_code_of_the_browser(outcome: Result<(), RunError>) -> Option<i32> {
    match outcome {
        Ok(()) => Some(0),
        Err(RunError::PlanNonZeroExits { exits }) => {
            assert_eq!(exits.len(), 1);
            assert_eq!(exits[0].instance, "browser");
            exits[0].status.code()
        }
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn every_headless_page_runs_in_a_browser_of_its_own_with_an_empty_profile() {
    let games = Games::new();
    let table = |name: &str| format!("name = '{name}'\ntarget = 'web'\nview = 'headless'");
    let script = |name: &str| format!("{}{}{SLEEP}", running_as(name), opening_as(name));
    let finished = games.run_beside(
        &[(&table("one"), &script("one")), (&table("two"), &script("two"))],
        None,
        || {
            for name in ["one", "two"] {
                assert!(is_page(&get(&games.address(name)).unwrap()));
            }
            true
        },
    );
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    let profiles = ["one", "two"].map(|name| {
        let arguments = games.arguments(name);
        assert!(arguments.iter().any(|argument| argument == "--headless=new"));
        let expected = [("instance.name", name), ("instance.view", "headless")];
        assert_eq!(
            page_launch_values(&games.address(name)),
            expected.map(|(key, value)| (key.to_owned(), value.to_owned())).into()
        );
        assert_eq!(games.read(&format!("{name}.profile")), "");
        let mut profiles = arguments
            .iter()
            .filter_map(|argument| argument.strip_prefix("--user-data-dir="));
        PathBuf::from(profiles.next().unwrap())
    });
    assert_ne!(profiles[0], profiles[1]);
    for profile in profiles {
        assert!(!profile.exists());
    }
    games.assert_gone(&["one", "two"]);
    games.assert_pages_were_served(&[]);
    assert_eq!(finished.stdout, "");
    assert_eq!(
        finished.stderr,
        "[one] opened in a headless browser\n[two] opened in a headless browser\n"
    );
}

#[test]
fn a_headless_page_opens_with_the_values_it_waited_for_and_none_is_shown() {
    let games = Games::new();
    let browser = format!("{HEADLESS}\nlaunch = {{ 'net.connect' = '{{server:net.bound.quic}}' }}");
    let finished = games.run_beside(
        &[
            (&browser, &format!("{}{SLEEP}", opening_as("browser"))),
            (SERVER, &format!("{PUBLISH}\n{SLEEP}")),
        ],
        None,
        || !games.address("browser").is_empty(),
    );
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    assert_eq!(
        page_launch_values(&games.address("browser"))["net.connect"],
        "quic://127.0.0.1:7777"
    );
    assert_eq!(finished.stdout, "[server] published net.bound.quic\n");
    assert_eq!(
        finished.stderr,
        "[browser] waits for 'net.bound.quic' of 'server'\n[browser] opened in a headless browser\n"
    );
}

#[test]
fn the_exit_of_a_headless_browser_counts_like_that_of_a_native_instance() {
    for status in [0, 6] {
        let games = Games::new();
        let script = format!("{}sleep 0.3\ntouch finished\nexit {status}", after("solo-ended"));
        let started = Instant::now();
        let finished = games.run(&[(HEADLESS, &script), ("name = 'solo'", "touch solo-ended")], None);
        assert!(started.elapsed() < RUN_LIMIT);
        assert_eq!(exit_code_of_the_browser(finished.outcome), Some(status));
        assert!(games.path("finished").exists());
        assert!(
            finished
                .stderr
                .ends_with(&format!("[browser] ended with exit status: {status}\n")),
            "{}",
            finished.stderr
        );
    }
}

/// Its last lines can still be on their way when it ends.
#[test]
fn a_headless_browser_that_ended_is_listened_to_for_a_while() {
    let games = Games::new();
    let started = Instant::now();
    let finished = games.run(&[(HEADLESS, "exit 0")], None);
    finished.outcome.unwrap();
    assert!(started.elapsed() >= OUTPUT_GRACE);
    assert!(started.elapsed() < RUN_LIMIT);
}

#[test]
fn a_plan_ends_with_its_headless_pages_while_one_in_a_window_is_open() {
    let games = Games::new();
    let started = Instant::now();
    let bot = "name = 'bot'\ntarget = 'web'\nview = 'headless'";
    let finished = games.run(&[(BROWSER, "touch opened"), (bot, &after("opened"))], None);
    finished.outcome.unwrap();
    assert!(started.elapsed() < RUN_LIMIT);
    games.assert_pages_were_served(&["browser"]);
}

#[test]
fn no_process_of_a_headless_browser_outlives_the_run() {
    for (ending, smoke, cancelled) in [
        ("exit 0", None, false),
        (SLEEP, Some(Duration::from_secs(1)), false),
        (SLEEP, None, true),
    ] {
        let games = Games::new();
        let script = format!(
            "{}sleep 60 &\necho $! > helper.part\nmv helper.part helper.pid\n{ending}",
            running_as("browser")
        );
        let finished = games.run_beside(&[(HEADLESS, &script)], smoke, || {
            wait_until(|| games.path("helper.pid").exists());
            cancelled
        });
        if cancelled {
            assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
        } else {
            finished.outcome.unwrap();
        }
        games.assert_gone(&["browser", "helper"]);
    }
}

#[test]
fn a_cancelled_plan_ends_its_headless_browsers_before_it_waits_for_its_servers() {
    let games = Games::new();
    let server = format!(
        "trap 'while kill -0 $(cat browser.pid) 2>/dev/null; do sleep 0.02; done; touch saved; exit 0' TERM\n\
         {}while :; do sleep 0.05; done",
        running_as("server")
    );
    let browser = format!("{}{SLEEP}", running_as("browser"));
    let started = Instant::now();
    let finished = games.run_until(&[(SERVER, &server), (HEADLESS, &browser)], None, || {
        games.path("server.pid").exists() && games.path("browser.pid").exists()
    });
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    assert!(started.elapsed() < RUN_LIMIT);
    assert!(games.path("saved").exists());
    games.assert_gone(&["server", "browser"]);
}

#[test]
fn a_headless_browser_that_ends_before_the_value_another_waits_for_ends_the_plan() {
    let games = Games::new();
    let client = "name = 'client'\nlaunch = { 'game.peer' = '{browser:game.id}' }";
    let finished = games.run(&[(HEADLESS, "exit 5"), (client, "touch client-started")], None);
    assert_eq!(
        finished.outcome.unwrap_err().to_string(),
        "'browser' ended with exit status: 5 before it published 'game.id', which instance 'client' waits for"
    );
    assert!(!games.path("client-started").exists());
}

#[test]
fn a_smoke_run_wants_every_headless_browser_to_run_at_its_end() {
    let games = Games::new();
    let smoke = Duration::from_secs(1);
    let started = Instant::now();
    games.run(&[(HEADLESS, SLEEP)], Some(smoke)).outcome.unwrap();
    assert!(started.elapsed() >= smoke);
    assert!(started.elapsed() < RUN_LIMIT);

    let error = games.run(&[(HEADLESS, "exit 0")], Some(RUN_LIMIT)).outcome.unwrap_err();
    let RunError::PlanSmokeNotRunning { waiting, failed, exits } = &error else {
        panic!("{error}");
    };
    assert!(waiting.is_empty() && failed.is_empty());
    assert_eq!(exit_codes(exits), [("browser", Some(0))]);
}

#[test]
fn a_smoke_run_fails_for_every_page_that_shows_an_error() {
    let games = Games::new();
    let smoke = Duration::from_secs(3);
    let headless = |name: &str| format!("name = '{name}'\ntarget = 'web'\nview = 'headless'");
    let stays = |name: &str| format!("{}{SLEEP}", opening_as(name));
    let started = Instant::now();
    let finished = games.run_beside(
        &[
            (BROWSER, &opening_as("browser")),
            (&headless("bot"), &stays("bot")),
            (&headless("fine"), &stays("fine")),
        ],
        Some(smoke),
        || {
            let shown = [("failure", "Error: no WebGPU\\n    at start"), ("info", "after")];
            write_console(&games.address("browser"), "browser", &shown);
            write_console(&games.address("bot"), "bot", &[("failure", "lost")]);
            write_console(&games.address("fine"), "fine", &[("error", "only written")]);
            false
        },
    );
    let error = finished.outcome.unwrap_err();
    let RunError::PlanSmokeNotRunning { waiting, failed, exits } = &error else {
        panic!("{error}");
    };
    assert!(waiting.is_empty() && exits.is_empty());
    assert_eq!(failed, &["browser", "bot"]);
    assert_eq!(
        error.to_string(),
        "not every instance of the plan ran for the smoke duration: 'browser' shows an error in its page, \
         'bot' shows an error in its page"
    );
    assert!(started.elapsed() >= smoke);
    assert!(started.elapsed() < RUN_LIMIT);
    assert_eq!(finished.stdout, "[browser] after\n");
    for line in [
        "[browser] Error: no WebGPU\n[browser]     at start\n",
        "[bot] lost\n",
        "[fine] only written\n",
    ] {
        assert!(finished.stderr.contains(line), "{}", finished.stderr);
    }
}

#[test]
fn a_headless_browser_that_cannot_start_ends_the_run_with_the_name_of_its_instance() {
    let games = Games::new();
    std::fs::remove_file(games.path("chrome")).unwrap();
    let browser = format!("{HEADLESS}\nlaunch = {{ 'net.connect' = '{{server:net.bound.quic}}' }}");
    let server = format!("{}{PUBLISH}\n{SLEEP}", running_as("server"));
    let finished = games.run(&[(&browser, SLEEP), (SERVER, &server)], None);
    let error = finished.outcome.unwrap_err();
    let RunError::PlanPageNotOpened { instance, source } = &error else {
        panic!("{error}");
    };
    assert_eq!(instance, "browser");
    assert!(
        matches!(&**source, RunError::HeadlessBrowser(HeadlessBrowserError::Spawn(_))),
        "{source:?}"
    );
    for shown in [
        &error.to_string(),
        &format!("{error:?}"),
        &finished.stdout,
        &finished.stderr,
    ] {
        assert!(!shown.contains("7777"), "{shown}");
    }
    games.assert_gone(&["server"]);
}

#[test]
fn what_each_page_writes_is_shown_by_its_level_after_the_name_of_its_instance() {
    let games = Games::new();
    let bot = "name = 'bot'\ntarget = 'web'\nview = 'headless'";
    let finished = games.run_beside(
        &[
            (BROWSER, &opening_as("browser")),
            (bot, &format!("{}{SLEEP}", opening_as("bot"))),
        ],
        None,
        || {
            let [browser, bot] = ["browser", "bot"].map(|name| games.address(name));
            let first = [("info", "ready"), ("warning", "slow"), ("error", "two\\r\\n lines\\n")];
            write_console(&browser, "browser", &first);
            write_console(&bot, "bot", &[("info", "ready"), ("error", "lost")]);
            true
        },
    );
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    assert_eq!(finished.stdout, "[browser] ready\n[bot] ready\n");
    assert_eq!(
        finished.stderr,
        "[browser] opened in the browser\n[bot] opened in a headless browser\n\
         [browser] slow\n[browser] two\n[browser]  lines\n[browser] \n[bot] lost\n"
    );
}

#[test]
fn a_value_a_page_publishes_starts_the_instance_that_waits_for_it_and_is_not_shown() {
    for (view, opened, stays) in [
        ("window", "in the browser", ""),
        ("headless", "in a headless browser", SLEEP),
    ] {
        let games = Games::new();
        let client = "name = 'client'\nessential = true\nlaunch = { 'game.peer' = '{browser:game.id}' }";
        let finished = games.run_beside(
            &[
                (client, "printf %s \"$ACACIA_GAME_PEER\" > peer"),
                (
                    &format!("{BROWSER}\nview = '{view}'"),
                    &format!("{}{stays}", opening_as("browser")),
                ),
            ],
            None,
            || {
                let lines = [("info", "first\\nacacia:published game.id=secret"), ("info", "last")];
                write_console(&games.address("browser"), "browser", &lines);
                false
            },
        );
        finished.outcome.unwrap();
        assert_eq!(games.read("peer"), "secret");
        assert_eq!(
            finished.stdout,
            "[browser] first\n[browser] published game.id\n[browser] last\n"
        );
        assert_eq!(
            finished.stderr,
            format!(
                "[client] waits for 'game.id' of 'browser'\n[browser] opened {opened}\n\
                 [client] ended with exit status: 0\n"
            )
        );
    }
}

#[test]
fn the_launch_values_in_the_address_of_a_page_are_not_shown_with_its_lines() {
    let games = Games::new();
    let browser = format!("{BROWSER}\nlaunch = {{ 'game.token' = 'very secret' }}");
    let finished = games.run_beside(&[(&browser, &opening_as("browser"))], None, || {
        let address = games.address("browser");
        assert!(address.contains("very%20secret"), "{address}");
        let trace = format!("Error: lost\\n    at {address}:3:5\\n    at {address}:9:1");
        write_console(&address, "browser", &[("error", &trace)]);
        true
    });
    assert!(matches!(finished.outcome, Err(RunError::Interrupted)));
    let opened = games.opened();
    let (origin, _) = opened[0].split_once("/?").unwrap();
    assert_eq!(
        finished.stderr,
        format!(
            "[browser] opened in the browser\n[browser] Error: lost\n\
             [browser]     at {origin}/:3:5\n[browser]     at {origin}/:9:1\n"
        )
    );
}

/// An output that writes a line only once it is allowed to, and keeps none.
struct Held<'a> {
    /// How many lines were to be written.
    lines: &'a AtomicUsize,
    /// How many of them may be.
    allowed: &'a AtomicUsize,
}

impl Write for Held<'_> {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        let line = self.lines.fetch_add(1, Ordering::AcqRel) + 1;
        wait_until(|| self.allowed.load(Ordering::Acquire) >= line);
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_page_that_lost_lines_is_named_once() {
    let games = Games::new();
    let (lines, allowed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let reached = |count: usize| wait_until(|| lines.load(Ordering::Acquire) == count);
    let text = "x".repeat(6 * 1024 * 1024);
    let written = OnceLock::new();
    let write = || {
        let address = games.address("browser");
        for shown in [0, 3] {
            write_console(&address, "browser", &[("info", "held")]);
            reached(shown + 1);
            for _ in 0..3 {
                write_console(&address, "browser", &[("info", &text)]);
            }
            allowed.store(shown + 3, Ordering::Release);
            reached(shown + 3);
        }
        true
    };
    let mut stderr = Vec::new();
    let output = Output {
        stdout: &mut Held {
            lines: &lines,
            allowed: &allowed,
        },
        stderr: &mut stderr,
    };
    let script = opening_as("browser");
    let instances = [(BROWSER, script.as_str())];
    let outcome = games.supervise(&instances, None, || *written.get_or_init(&write), output);
    assert!(matches!(outcome, Err(RunError::Interrupted)), "{outcome:?}");
    assert_eq!(lines.into_inner(), 6);
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        format!("[browser] opened in the browser\n{LOST_LINES}")
    );
}

#[test]
fn a_line_of_a_page_that_cannot_be_shown_ends_the_run_after_those_that_came_with_it() {
    let games = Games::new();
    let mut stderr = Vec::new();
    let output = Output {
        stdout: &mut Closed,
        stderr: &mut stderr,
    };
    let written = OnceLock::new();
    let write = || {
        let lines = [("info", "lost"), ("error", "shown")];
        write_console(&games.address("browser"), "browser", &lines);
        false
    };
    let script = opening_as("browser");
    let instances = [(BROWSER, script.as_str())];
    let outcome = games.supervise(&instances, None, || *written.get_or_init(&write), output);
    assert!(
        matches!(&outcome, Err(RunError::IO(error)) if error.kind() == io::ErrorKind::BrokenPipe),
        "{outcome:?}"
    );
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "[browser] opened in the browser\n[browser] shown\n"
    );
}

#[test]
fn what_a_page_wrote_before_the_run_ended_is_shown() {
    let games = Games::new();
    let plan = plan(&[BROWSER]);
    let launches = [InstanceLaunch {
        instance: &plan.instances()[0],
        product: games.path("bundle"),
    }];
    write_unix_script(games.directory.path(), "browser.sh", OPENS);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let output = Output {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let cancellation = AtomicBool::new(false);
    let open_page = |address: &str| {
        write_console(address, "browser", &[("info", "last")]);
        cancellation.store(true, Ordering::Release);
        games.open(address)
    };
    let outcome = supervise(&launches, &open_page, None, None, &cancellation, RUN_LIMIT, output);
    assert!(matches!(outcome, Err(RunError::Interrupted)));
    assert_eq!(String::from_utf8(stdout).unwrap(), "[browser] last\n");
    games.assert_pages_were_served(&["browser"]);
}
