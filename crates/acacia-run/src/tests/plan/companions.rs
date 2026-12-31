//! Plans without one of their instances. The test stands in for the caller that
//! runs the game of that one.

use std::{collections::BTreeMap, fs::File};

use acacia_asset::RuntimeRole;
use acacia_build::TargetPlatform;
use acacia_file_lock::FileLock;
use acacia_project::play_plan::InstanceTarget;

use super::*;
use crate::run::{
    Companions,
    plan::{
        companions::{CompanionLaunch, GameBuilds},
        tests::{builds, companions},
    },
};

/// Runs the script of its instance, as one executable plays every native
/// instance of its role.
const GAME: &str = "exec \"./$ACACIA_INSTANCE_NAME.sh\"";

/// The script of the replaced instance, which nothing may run.
const REPLACED: &str = "touch replaced-started";

/// What the companions told their caller so far.
#[derive(Default)]
struct Told {
    /// As a log shows them.
    lines: Vec<String>,
    /// The instance, the key and the value of each published launch value.
    published: Vec<[String; 3]>,
    environment: Option<BTreeMap<String, String>>,
    ended: Option<RunError>,
    settled: usize,
}

impl Told {
    fn take(&mut self, event: CompanionEvent) {
        match event {
            CompanionEvent::Line { instance, text } => self.lines.push(format!("[{instance}] {text}")),
            CompanionEvent::Published { instance, key, value } => self.published.push([instance, key, value]),
            CompanionEvent::Ready { environment } => assert!(self.environment.replace(environment).is_none()),
            CompanionEvent::Ended(error) => assert!(self.ended.replace(error).is_none()),
            CompanionEvent::Settled => self.settled += 1,
        }
    }

    /// Take what the companions tell until `enough` is satisfied.
    fn listen(&mut self, companions: &Companions, enough: impl Fn(&Self) -> bool) {
        let limit = Instant::now() + RUN_LIMIT;
        while !enough(self) {
            assert!(Instant::now() < limit, "{:?}", self.lines);
            if let Some(event) = companions.next_event(Duration::from_millis(10)) {
                self.take(event);
            }
        }
    }

    /// End the companions and take the rest of what they told.
    fn stop(&mut self, companions: &mut Companions) {
        companions.stop();
        while let Some(event) = companions.next_event(Duration::ZERO) {
            self.take(event);
        }
    }

    /// The error that ended the companions, once they told it.
    fn end(companions: &mut Companions) -> (RunError, Vec<String>) {
        let mut told = Self::default();
        told.listen(companions, |told| told.ended.is_some());
        let lines = told.lines.clone();
        told.stop(companions);
        (told.ended.unwrap(), lines)
    }
}

impl Games {
    /// The companions of `replaced` in a plan of these instances, each a table
    /// and a script.
    fn companions(&self, instances: &[(&str, &str)], replaced: &str) -> CompanionLaunch {
        let tables: Vec<&str> = instances.iter().map(|(table, _)| *table).collect();
        for (instance, (_, script)) in plan(&tables).instances().iter().zip(instances) {
            write_unix_script(self.directory.path(), &format!("{}.sh", instance.name()), script);
        }
        let game = write_unix_script(self.directory.path(), "game", GAME);
        companions(&tables, replaced)
            .unwrap()
            .launch(&mut builds(self.directory.path()), |_, _, _, _| Ok(game.clone()))
            .unwrap()
    }

    /// Start the game `server` alone as a run of this folder whose build of it
    /// stages `run` and bundles what [`SERVES_ITS_DATA`] shows. The run's
    /// builds come back with the game once it showed what it started with.
    fn serve(&self, server: &ResolvedInstance, run: &str) -> (GameBuilds, Companions, Told) {
        let mut builds = builds(self.directory.path());
        let launch = builds
            .alone(server, None, |_, role, runs_on, bundle_dir| {
                assert_eq!((role, runs_on), (RuntimeRole::Server, InstanceTarget::Native));
                Ok(self.build_server(run, bundle_dir))
            })
            .unwrap();
        let companions = launch.start().unwrap();
        let mut told = Told::default();
        told.listen(&companions, |told| !told.lines.is_empty());
        (builds, companions, told)
    }

    /// Build the server as `acacia-build` does: stage the data of `run` in the
    /// product that every build of it shares, then bundle that data with the
    /// game into `bundle_dir`, in place of what was there.
    fn build_server(&self, run: &str, bundle_dir: &Path) -> PathBuf {
        let staged = self.path("builds/server/host/dev/linked/data");
        let _ = std::fs::remove_dir_all(&staged);
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("runtime.bin"), run).unwrap();
        let _ = std::fs::remove_dir_all(bundle_dir);
        std::fs::create_dir_all(bundle_dir.join("data")).unwrap();
        std::fs::copy(staged.join("runtime.bin"), bundle_dir.join("data/runtime.bin")).unwrap();
        let go = self.path("go");
        write_unix_script(
            bundle_dir,
            "server",
            &SERVES_ITS_DATA.replace("{go}", go.to_str().unwrap()),
        )
    }

    /// The names of the folders of runs.
    fn runs(&self) -> Vec<String> {
        self.entries(|entry| entry.file_type().unwrap().is_dir())
    }

    /// The names in the folder that holds the folder of each run, of the
    /// entries that `keep` keeps.
    fn entries(&self, keep: impl Fn(&std::fs::DirEntry) -> bool) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path("builds/runs"))
            .unwrap()
            .map(Result::unwrap)
            .filter(keep)
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Leave what a run named `name` leaves when it ends without removing it:
    /// its folder with a bundle, and its lock file, which is returned.
    fn left_by_a_run(&self, name: &str) -> PathBuf {
        let runs = self.path("builds/runs");
        let bundle = format!("server-{}", TargetPlatform::detect_host().package_token());
        std::fs::create_dir_all(runs.join(name).join(bundle)).unwrap();
        let lock_file = runs.join(format!("{name}.lock"));
        std::fs::write(&lock_file, "").unwrap();
        lock_file
    }

    /// Run a game of this folder's project from a build that bundles nothing,
    /// and end the run.
    fn run_once(&self) {
        let mut builds = builds(self.directory.path());
        let launch = builds
            .alone(&server(), None, |_, _, _, bundle_dir| Ok(bundle_dir.join("server")))
            .unwrap();
        drop(launch);
    }
}

/// A server that shows the data it started with, and once `{go}` exists the
/// data it has then.
const SERVES_ITS_DATA: &str = "echo \"started with $(cat data/runtime.bin)\"\n\
                               while [ ! -e '{go}' ]; do sleep 0.02; done\n\
                               echo \"now has $(cat data/runtime.bin 2>&1)\"\nexec sleep 60";

/// The only instance of a plan of one essential server.
fn server() -> ResolvedInstance {
    plan(&[format!("{SERVER}\nessential = true").as_str()]).instances()[0].clone()
}

#[test]
fn two_runs_in_one_project_folder_each_keep_the_server_they_built_and_started() {
    let games = Games::new();
    let server = server();
    let (_first_builds, mut first, mut first_told) = games.serve(&server, "first");
    let (_second_builds, mut second, mut second_told) = games.serve(&server, "second");
    std::fs::write(games.path("go"), "").unwrap();
    for (run, companions, told) in [
        ("first", &mut first, &mut first_told),
        ("second", &mut second, &mut second_told),
    ] {
        told.listen(companions, |told| told.lines.len() == 2);
        assert_eq!(
            told.lines,
            [
                format!("[server] started with {run}"),
                format!("[server] now has {run}")
            ]
        );
        told.stop(companions);
    }
}

#[test]
fn the_folder_of_a_run_goes_once_its_builds_and_launches_are_gone_and_its_games_have_ended() {
    let games = Games::new();
    let (started, mut companions, mut told) = games.serve(&server(), "only");
    assert_eq!(games.runs().len(), 1);
    drop(started);
    assert_eq!(games.runs().len(), 1, "the server still runs from it");
    told.stop(&mut companions);
    assert_eq!(games.entries(|_| true), Vec::<String>::new());

    let mut unstarted = builds(games.directory.path());
    let launch = unstarted
        .alone(&server(), None, |_, _, _, bundle_dir| {
            Ok(games.build_server("unstarted", bundle_dir))
        })
        .unwrap();
    drop(unstarted);
    assert_eq!(games.runs().len(), 1, "the launch still holds it");
    drop(launch);
    assert_eq!(games.entries(|_| true), Vec::<String>::new());
}

#[test]
fn a_run_keeps_the_folder_of_a_run_whose_lock_is_held_though_its_process_id_ended() {
    let games = Games::new();
    let mut ended = Command::new("true").spawn().unwrap();
    ended.wait().unwrap();
    let name = format!("{}-0", ended.id());
    let lock_file = games.left_by_a_run(&name);
    let file = File::options().read(true).write(true).open(lock_file).unwrap();
    let held = FileLock::lock(file).unwrap();
    games.run_once();
    assert_eq!(games.runs(), [name]);
    drop(held);
}

#[test]
fn a_run_removes_the_folder_of_each_run_whose_lock_is_free_and_its_lock_file() {
    let games = Games::new();
    games.left_by_a_run("left");
    games.run_once();
    assert_eq!(games.entries(|_| true), Vec::<String>::new());
}

#[test]
fn a_live_process_with_the_id_of_an_ended_run_keeps_nothing_of_it() {
    let games = Games::new();
    games.left_by_a_run(&format!("{}-7", std::process::id()));
    games.run_once();
    assert_eq!(games.entries(|_| true), Vec::<String>::new());
}

#[test]
fn the_replaced_instance_gets_its_environment_once_everything_it_refers_to_is_published() {
    let games = Games::new();
    let client = "name = 'client'\nworld = 'assets/worlds/arena.acacia'\n\
                  launch.'net.connect' = '{server:net.bound.quic}'\n\
                  launch.'net.quic.trust' = 'pin:{server:net.quic.pin}'";
    let server = format!(
        "{}{PUBLISH}\n{}echo 'acacia:published net.quic.pin=secret'\n{SLEEP}",
        running_as("server"),
        after("go")
    );
    let mut companions = games
        .companions(&[(client, REPLACED), (SERVER, &server)], "client")
        .start()
        .unwrap();
    let mut told = Told::default();
    told.listen(&companions, |told| told.lines.len() == 2);
    assert_eq!(
        told.lines,
        [
            "[client] waits for 'net.bound.quic' of 'server', 'net.quic.pin' of 'server'",
            "[server] published net.bound.quic",
        ]
    );
    thread::sleep(2 * CANCELLATION_POLL);
    while let Some(event) = companions.next_event(Duration::ZERO) {
        told.take(event);
    }
    assert!(told.environment.is_none());

    std::fs::write(games.path("go"), "").unwrap();
    told.listen(&companions, |told| told.environment.is_some());
    let expected = [
        ("ACACIA_INSTANCE_NAME", "client"),
        ("ACACIA_INSTANCE_VIEW", "window"),
        ("ACACIA_NET_CONNECT", "quic://127.0.0.1:7777"),
        ("ACACIA_NET_QUIC_TRUST", "pin:secret"),
        ("ACACIA_WORLD_STARTUP", "assets/worlds/arena.acacia"),
    ];
    assert_eq!(
        told.environment.take().unwrap(),
        expected.map(|(key, value)| (key.to_owned(), value.to_owned())).into()
    );
    let server = games.read("server.pid").trim().parse().unwrap();
    assert!(process_is_running(server).unwrap());

    told.stop(&mut companions);
    assert!(!process_is_running(server).unwrap());
    assert_eq!(told.lines[2..], ["[server] published net.quic.pin"]);
    assert!(told.environment.is_none() && told.ended.is_none());
    assert!(!games.path("replaced-started").exists());
}

#[test]
fn a_game_alone_tells_each_value_it_publishes_and_any_end_of_its_own() {
    let games = Games::new();
    let instance = plan(&["name = 'server'\nrole = 'server'\nessential = true"]).instances()[0].clone();
    let script = format!("{PUBLISH}\n{}exit 0", after("go"));
    write_unix_script(games.directory.path(), "server.sh", &script);
    let game = write_unix_script(games.directory.path(), "game", GAME);
    let mut builds = builds(games.directory.path());
    let launch = builds.alone(&instance, None, |_, _, _, _| Ok(game.clone())).unwrap();
    let names: Vec<&str> = launch.instances().map(|instance| instance.name()).collect();
    assert_eq!(names, ["server"]);
    builds
        .alone(&instance, None, |_, _, _, _| panic!("its role is built already"))
        .unwrap();

    let mut companions = launch.start().unwrap();
    let mut told = Told::default();
    told.listen(&companions, |told| !told.lines.is_empty());
    assert_eq!(told.published, [["server", "net.bound.quic", "quic://127.0.0.1:7777"]]);
    assert_eq!(told.lines, ["[server] published net.bound.quic"]);
    assert!(told.environment.is_none() && told.ended.is_none());

    std::fs::write(games.path("go"), "").unwrap();
    let (error, _) = Told::end(&mut companions);
    assert_eq!(
        error.to_string(),
        "'server' ended with exit status: 0 before the game beside it did"
    );
}

#[test]
fn an_instance_that_refers_to_nothing_is_ready_at_once_even_alone() {
    let games = Games::new();
    let mut companions = games
        .companions(&[("name = 'solo'", REPLACED)], "solo")
        .start()
        .unwrap();
    let mut told = Told::default();
    told.listen(&companions, |told| told.environment.is_some());
    thread::sleep(2 * CANCELLATION_POLL);
    told.stop(&mut companions);
    assert_eq!(told.environment.unwrap()["ACACIA_INSTANCE_NAME"], "solo");
    assert!(told.ended.is_none() && told.lines.is_empty());
    assert!(!games.path("replaced-started").exists());
}

#[test]
fn companions_start_once_what_they_refer_to_is_published() {
    let games = Games::new();
    let relay = "name = 'relay'\nlaunch = { 'net.connect' = '{server:net.bound.quic}' }";
    let client = "name = 'client'\nlaunch = { 'net.connect' = '{relay:net.bound.ws}' }";
    let relays =
        format!("test -e server-started && echo \"acacia:published net.bound.ws=$ACACIA_NET_CONNECT\"\n{SLEEP}");
    let mut companions = games
        .companions(
            &[
                (client, REPLACED),
                (relay, &relays),
                (SERVER, &format!("touch server-started\n{PUBLISH}\n{SLEEP}")),
            ],
            "client",
        )
        .start()
        .unwrap();
    let mut told = Told::default();
    told.listen(&companions, |told| told.environment.is_some());
    told.stop(&mut companions);
    assert_eq!(told.environment.unwrap()["ACACIA_NET_CONNECT"], "quic://127.0.0.1:7777");
    assert_eq!(
        told.lines,
        [
            "[relay] waits for 'net.bound.quic' of 'server'",
            "[client] waits for 'net.bound.ws' of 'relay'",
            "[server] published net.bound.quic",
            "[relay] published net.bound.ws",
        ]
    );
}

#[test]
fn a_server_ends_in_order_and_a_player_at_once_whether_they_are_stopped_or_dropped() {
    let looping = "echo ready\nwhile :; do sleep 0.05; done";
    // Some shells report the end of the `sleep` on standard error.
    let server = format!(
        "exec 2> /dev/null\ntrap 'echo saving; touch saved; exit 0' TERM\n{}{looping}",
        running_as("server")
    );
    let bot = format!("trap 'touch bot-asked' TERM\n{}{looping}", running_as("bot"));
    for dropped in [false, true] {
        let games = Games::new();
        let essential = format!("{SERVER}\nessential = true");
        let instances = [
            (&*essential, &*server),
            ("name = 'bot'", &bot),
            ("name = 'client'", REPLACED),
        ];
        let mut companions = games.companions(&instances, "client").start().unwrap();
        let mut told = Told::default();
        told.listen(&companions, |told| {
            told.lines.iter().filter(|line| line.ends_with("ready")).count() == 2
        });
        if dropped {
            drop(companions);
        } else {
            told.stop(&mut companions);
            assert_eq!(told.lines.last().unwrap(), "[server] saving");
            assert!(told.ended.is_none());
        }
        for name in ["server", "bot"] {
            let pid = games.read(&format!("{name}.pid")).trim().parse().unwrap();
            assert!(!process_is_running(pid).unwrap());
        }
        assert!(games.path("saved").exists());
        assert!(!games.path("bot-asked").exists());
    }
}

#[test]
fn a_companion_that_fails_and_an_essential_one_that_ends_are_told_by_name_after_their_last_lines() {
    for (essential, status) in [(false, 3), (true, 0), (true, 3)] {
        let games = Games::new();
        let server = format!("{SERVER}\nessential = {essential}");
        let mut companions = games
            .companions(
                &[
                    ("name = 'bot'", &format!("{}{SLEEP}", running_as("bot"))),
                    (&server, &format!("{}echo last words\nexit {status}", after("bot.pid"))),
                    ("name = 'client'", REPLACED),
                ],
                "client",
            )
            .start()
            .unwrap();
        let (error, lines) = Told::end(&mut companions);
        let exit = error.instance_exit().unwrap();
        assert_eq!((exit.instance.as_str(), exit.status.code()), ("server", Some(status)));
        assert_eq!(
            error.to_string(),
            format!("'server' ended with exit status: {status} before the game beside it did")
        );
        assert_eq!(
            lines,
            [
                "[server] last words".to_owned(),
                format!("[server] ended with exit status: {status}")
            ]
        );
        games.assert_gone(&["bot"]);
    }
}

#[test]
fn a_companion_that_ends_well_leaves_the_others_and_the_replaced_instance_running() {
    let games = Games::new();
    let mut companions = games
        .companions(
            &[
                ("name = 'bot'", "exit 0"),
                (SERVER, &format!("{}{PUBLISH}\nexit 0", after("go"))),
                (CLIENT, REPLACED),
            ],
            "client",
        )
        .start()
        .unwrap();
    let mut told = Told::default();
    let ended = |told: &Told, name: &str| told.lines.contains(&format!("[{name}] ended with exit status: 0"));
    told.listen(&companions, |told| ended(told, "bot"));
    assert!(told.environment.is_none());
    std::fs::write(games.path("go"), "").unwrap();
    told.listen(&companions, |told| ended(told, "server"));
    thread::sleep(2 * CANCELLATION_POLL);
    told.stop(&mut companions);
    assert_eq!(told.environment.unwrap()["ACACIA_NET_CONNECT"], "quic://127.0.0.1:7777");
    assert!(told.ended.is_none());
}

#[test]
fn a_companion_that_ends_without_the_value_the_replaced_instance_waits_for_is_told() {
    let games = Games::new();
    let mut companions = games
        .companions(&[(SERVER, "exit 0"), (CLIENT, REPLACED)], "client")
        .start()
        .unwrap();
    let (error, _) = Told::end(&mut companions);
    assert_eq!(
        error.to_string(),
        "'server' ended with exit status: 0 before it published 'net.bound.quic', which instance 'client' waits for"
    );
    assert_eq!(error.instance_exit().unwrap().instance, "server");
}

#[test]
fn a_companion_that_cannot_be_started_is_told_and_is_no_exit() {
    let games = Games::new();
    let missing = games.path("missing");
    let mut started = companions(&[SERVER, CLIENT], "client")
        .unwrap()
        .launch(&mut builds(games.directory.path()), |_, _, _, _| Ok(missing.clone()))
        .unwrap()
        .start()
        .unwrap();
    let (error, _) = Told::end(&mut started);
    let RunError::PlanInstanceSpawn { instance, path, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!((instance.as_str(), path), ("server", &missing));
    assert!(error.instance_exit().is_none());
}

#[test]
fn companions_that_run_settle_once_for_each_time_they_are_asked() {
    let games = Games::new();
    let server = format!("{PUBLISH}\n{SLEEP}");
    let mut companions = games
        .companions(&[(SERVER, &server), (CLIENT, REPLACED)], "client")
        .start()
        .unwrap();
    let mut told = Told::default();
    told.listen(&companions, |told| told.environment.is_some());
    thread::sleep(2 * CANCELLATION_POLL);
    while let Some(event) = companions.next_event(Duration::ZERO) {
        told.take(event);
    }
    assert_eq!(told.settled, 0);
    for asked in 1..=2 {
        companions.settle();
        told.listen(&companions, |told| told.settled == asked);
        thread::sleep(2 * CANCELLATION_POLL);
    }
    told.stop(&mut companions);
    assert_eq!(told.settled, 2);
    assert!(told.ended.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn an_end_before_the_companions_are_asked_to_settle_is_told_first() {
    for (status, failed) in [(0, false), (3, true)] {
        let games = Games::new();
        // It leaves the containment and holds the output open, so the end of
        // the server is told a while after it.
        let escaped = format!("{}{SLEEP}", running_as("escaped"));
        write_unix_script(games.directory.path(), "escaped.sh", &escaped);
        let server = format!(
            "setsid ./escaped.sh &\n{}{}{}exit {status}",
            after("escaped.pid"),
            running_as("server"),
            after("go")
        );
        let mut companions = games
            .companions(&[(SERVER, &server), ("name = 'client'", REPLACED)], "client")
            .start()
            .unwrap();
        wait_until(|| games.path("server.pid").exists());
        let server = games.read("server.pid").trim().parse().unwrap();
        std::fs::write(games.path("go"), "").unwrap();
        wait_until(|| !process_is_running(server).unwrap());
        companions.settle();
        let mut told = Told::default();
        told.listen(&companions, |told| told.settled > 0 || told.ended.is_some());
        let killed = Command::new("kill")
            .args(["-KILL", games.read("escaped.pid").trim()])
            .status()
            .unwrap();
        assert!(killed.success(), "the descendant outlived the server");
        assert_eq!(told.ended.is_some(), failed);
        assert_eq!(told.lines, [format!("[server] ended with exit status: {status}")]);
        told.stop(&mut companions);
        assert_eq!(told.settled, usize::from(!failed));
    }
}

#[test]
fn every_start_makes_a_set_of_companions_of_its_own() {
    let games = Games::new();
    let server = format!("echo \"pid $$\"\n{PUBLISH}\n{SLEEP}");
    let launch = games.companions(&[(SERVER, &server), (CLIENT, REPLACED)], "client");
    let mut sets = [launch.start().unwrap(), launch.start().unwrap()];
    let pids = sets.each_ref().map(|companions| {
        let mut told = Told::default();
        told.listen(companions, |told| told.environment.is_some());
        let pid = told.lines.iter().find_map(|line| line.strip_prefix("[server] pid "));
        pid.unwrap().parse().unwrap()
    });
    assert_ne!(pids[0], pids[1]);
    sets[0].stop();
    assert!(!process_is_running(pids[0]).unwrap());
    assert!(process_is_running(pids[1]).unwrap());
    sets[1].stop();
    assert!(!process_is_running(pids[1]).unwrap());
}
