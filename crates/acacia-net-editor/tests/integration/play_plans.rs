//! The plans the crate offers Play, resolved as Play resolves them.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

use acacia_editor::package::{PlayPreset, PresetCounts};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_protocol::{EditorRegistry, ensure_editor_registry_with};
use acacia_net_editor::{PACKAGE, register};
use acacia_project::play_plan::{InstanceTarget, PlayPlan, ResolvedInstance};

const SERVER_AND_CLIENTS: &str = "Server + clients";
const HOST_AND_CLIENTS: &str = "Host + clients";
const SERVERS_AND_CLIENTS: &str = "Servers + clients";

/// What `read` finds in the preset `name`.
fn of_preset<T>(name: &str, read: impl Fn(&PlayPreset) -> T) -> T {
    let mut registry = EditorRegistry::default();
    register(&mut registry);
    let presets = registry.entries::<PlayPreset>();
    read(presets.iter().find(|preset| preset.name == name).unwrap())
}

/// The plan of the preset `name` for a number of servers, clients and bots.
fn plan(name: &str, [servers, clients, bots]: [u16; 3]) -> Result<PlayPlan, Box<dyn Error + Send + Sync>> {
    let counts = PresetCounts { servers, clients, bots };
    of_preset(name, |preset| (preset.plan)(Path::new("arena"), counts))
}

fn games(name: &str, counts: [u16; 3]) -> Vec<ResolvedInstance> {
    let plan = plan(name, counts).unwrap();
    plan.resolve().unwrap().instances().to_vec()
}

/// The name of `game` and what it is started as.
fn described(game: &ResolvedInstance) -> String {
    assert_eq!(game.target(), InstanceTarget::Native);
    assert_eq!(game.world(), None, "Play picks the world");
    let role = if game.role().is_server() { "server" } else { "client" };
    let essential = if game.essential() { ", essential" } else { "" };
    format!("{}: {role}, {}{essential}", game.name(), game.view().as_str())
}

fn all_described(name: &str, counts: [u16; 3]) -> Vec<String> {
    games(name, counts).iter().map(described).collect()
}

/// `<name>-1` to `<name>-<count>`, each followed by `rest`.
fn numbered(name: &str, count: u16, rest: &str) -> impl Iterator<Item = String> {
    (1..=count).map(move |number| format!("{name}-{number}{rest}"))
}

/// What each of `games` that others connect to publishes once it listens.
fn published(games: &[ResolvedInstance]) -> BTreeMap<String, BTreeMap<String, String>> {
    let listening = games.iter().filter(|game| game.essential());
    listening
        .map(|game| {
            let name = game.name();
            let values = [
                ("net.bound.quic", format!("quic://{name}.test:7777")),
                ("net.quic.pin", format!("certificate-of-{name}")),
            ];
            (
                name.to_owned(),
                values.map(|(key, value)| (key.to_owned(), value)).into(),
            )
        })
        .collect()
}

/// The launch values of a game named `name` that others connect to.
fn listening(name: &str, view: &str) -> BTreeMap<String, String> {
    launch_values([
        ("instance.name", name),
        ("instance.view", view),
        ("net.listen", "quic://127.0.0.1:0"),
        ("net.quic.identity", "dev"),
    ])
}

/// The launch values of a game named `name` that connects to `server`.
fn connecting(name: &str, view: &str, server: &str) -> BTreeMap<String, String> {
    launch_values([
        ("instance.name", name),
        ("instance.view", view),
        ("net.connect", &format!("quic://{server}.test:7777")),
        ("net.quic.trust", &format!("pin:certificate-of-{server}")),
    ])
}

fn launch_values(values: [(&str, &str); 4]) -> BTreeMap<String, String> {
    values.map(|(key, value)| (key.to_owned(), value.to_owned())).into()
}

/// The launch values of every game, once those others connect to listen.
fn started_with(name: &str, counts: [u16; 3]) -> Vec<BTreeMap<String, String>> {
    let games = games(name, counts);
    let published = published(&games);
    let values = games
        .iter()
        .map(|game| game.launch_values(&published, &BTreeMap::new()).unwrap());
    values.collect()
}

/// Each client of "Servers + clients" with the server it connects to.
fn dealt(servers: u16, clients: u16) -> Vec<(String, String)> {
    let started = started_with(SERVERS_AND_CLIENTS, [servers, clients, 0]);
    let clients = started.into_iter().filter_map(|mut values| {
        let address = values.remove("net.connect")?;
        let server = address.strip_prefix("quic://")?.strip_suffix(".test:7777")?.to_owned();
        assert_eq!(values["net.quic.trust"], format!("pin:certificate-of-{server}"));
        Some((values.remove("instance.name")?, server))
    });
    clients.collect()
}

fn pairs<const N: usize>(pairs: [(&str, &str); N]) -> Vec<(String, String)> {
    pairs
        .map(|(client, server)| (client.to_owned(), server.to_owned()))
        .into()
}

#[test]
fn each_preset_takes_the_numbers_it_has_a_use_for() {
    for (name, defaults, limits) in [
        (SERVER_AND_CLIENTS, [0, 1, 0], [0, 16, 32]),
        (HOST_AND_CLIENTS, [0, 1, 0], [0, 16, 0]),
        (SERVERS_AND_CLIENTS, [2, 2, 0], [8, 16, 0]),
    ] {
        of_preset(name, |preset| {
            let PresetCounts { servers, clients, bots } = preset.counts;
            assert_eq!([servers, clients, bots].map(|count| count.default), defaults, "{name}");
            assert_eq!([servers, clients, bots].map(|count| count.limit), limits, "{name}");
        });
    }
}

#[test]
fn a_server_starts_with_its_clients_in_windows_and_its_bots_without() {
    let server = "server: server, headless, essential";
    assert_eq!(all_described(SERVER_AND_CLIENTS, [0, 0, 0]), [server]);
    assert_eq!(
        all_described(SERVER_AND_CLIENTS, [0, 1, 0]),
        [server, "client: client, window"]
    );
    assert_eq!(
        all_described(SERVER_AND_CLIENTS, [0, 0, 1]),
        [server, "bot: client, headless"]
    );
    let mut most = vec![server.to_owned()];
    most.extend(numbered("client", 16, ": client, window"));
    most.extend(numbered("bot", 32, ": client, headless"));
    assert_eq!(all_described(SERVER_AND_CLIENTS, [0, 16, 32]), most);
}

#[test]
fn a_host_is_a_client_in_a_window_that_the_plan_ends_with() {
    let host = "host: client, window, essential";
    assert_eq!(all_described(HOST_AND_CLIENTS, [0, 0, 0]), [host]);
    assert_eq!(
        all_described(HOST_AND_CLIENTS, [0, 1, 0]),
        [host, "client: client, window"]
    );
    let mut most = vec![host.to_owned()];
    most.extend(numbered("client", 16, ": client, window"));
    assert_eq!(all_described(HOST_AND_CLIENTS, [0, 16, 0]), most);
}

#[test]
fn several_servers_start_with_their_clients_in_windows() {
    let server = "server: server, headless, essential";
    assert_eq!(all_described(SERVERS_AND_CLIENTS, [1, 0, 0]), [server]);
    assert_eq!(
        all_described(SERVERS_AND_CLIENTS, [1, 1, 0]),
        [server, "client: client, window"]
    );
    for [servers, clients] in [[2, 2], [8, 16]] {
        let mut games: Vec<String> = numbered("server", servers, ": server, headless, essential").collect();
        games.extend(numbered("client", clients, ": client, window"));
        assert_eq!(all_described(SERVERS_AND_CLIENTS, [servers, clients, 0]), games);
    }
}

#[test]
fn several_servers_are_refused_without_one() {
    for clients in [0, 2] {
        let refusal = plan(SERVERS_AND_CLIENTS, [0, clients, 0]).unwrap_err();
        assert_eq!(refusal.to_string(), "it needs at least one server");
    }
}

#[test]
fn the_games_are_told_where_to_listen_and_what_to_connect_to() {
    assert_eq!(
        started_with(SERVER_AND_CLIENTS, [0, 2, 1]),
        [
            listening("server", "headless"),
            connecting("client-1", "window", "server"),
            connecting("client-2", "window", "server"),
            connecting("bot", "headless", "server"),
        ]
    );
    assert_eq!(
        started_with(HOST_AND_CLIENTS, [0, 2, 0]),
        [
            listening("host", "window"),
            connecting("client-1", "window", "host"),
            connecting("client-2", "window", "host"),
        ]
    );
    assert_eq!(
        started_with(SERVERS_AND_CLIENTS, [2, 2, 0]),
        [
            listening("server-1", "headless"),
            listening("server-2", "headless"),
            connecting("client-1", "window", "server-1"),
            connecting("client-2", "window", "server-2"),
        ]
    );
}

#[test]
fn only_the_games_that_connect_wait_for_another() {
    for (name, counts) in [
        (SERVER_AND_CLIENTS, [0, 1, 1]),
        (HOST_AND_CLIENTS, [0, 1, 0]),
        (SERVERS_AND_CLIENTS, [2, 2, 0]),
    ] {
        for game in games(name, counts) {
            let starts = game.launch_values(&BTreeMap::new(), &BTreeMap::new()).is_ok();
            assert_eq!(starts, game.essential(), "{name}: {}", game.name());
        }
    }
}

#[test]
fn the_clients_are_dealt_out_over_the_servers_in_turn() {
    assert_eq!(dealt(1, 1), pairs([("client", "server")]));
    assert_eq!(dealt(1, 2), pairs([("client-1", "server"), ("client-2", "server")]));
    assert_eq!(dealt(3, 1), pairs([("client", "server-1")]));
    assert_eq!(
        dealt(3, 5),
        pairs([
            ("client-1", "server-1"),
            ("client-2", "server-2"),
            ("client-3", "server-3"),
            ("client-4", "server-1"),
            ("client-5", "server-2"),
        ])
    );
    let most = dealt(8, 16);
    assert_eq!(most.len(), 16);
    assert_eq!(most[7], ("client-8".to_owned(), "server-8".to_owned()));
    assert_eq!(most[15], ("client-16".to_owned(), "server-8".to_owned()));
}

#[test]
fn play_offers_the_plans_only_where_networking_is_enabled() {
    ensure_editor_registry_with(register);
    let project = tempfile::tempdir().unwrap();
    let offered = |package: &str| -> Vec<String> {
        let manifest = format!(
            "[project]\nname = \"arena\"\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"{package}\"]\n"
        );
        std::fs::write(project.path().join("acacia.toml"), manifest).unwrap();
        let mut state = EditorState::default();
        state.set_project("arena", project.path().to_string_lossy(), "Loaded");
        let plans = EditorSession::from_state(state).play_plans().unwrap();
        plans.into_iter().map(|plan| plan.name).collect()
    };

    assert_eq!(
        offered(PACKAGE),
        ["Client", SERVER_AND_CLIENTS, HOST_AND_CLIENTS, SERVERS_AND_CLIENTS]
    );
    assert_eq!(offered("acacia-http"), ["Client"]);
}
