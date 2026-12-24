//! The plans networking offers, each played in real children: a C# game that
//! listens and connects as its launch values say.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_asset::RuntimeRole;
use acacia_editor::package::PresetCounts;
use acacia_editor::play::PlaySessionState;
use acacia_editor::session::{EditorSession, PlayPlanSource};
use acacia_editor::state::ConsoleLevel;
use acacia_editor::test_play_project::{
    ROLES, build_image, build_managed_scripts, is_running, open_session, published_values, share_target,
    write_import_manifest, write_managed_scripts,
};
use acacia_editor_protocol::ensure_editor_registry_with;
use acacia_net_editor::{PACKAGE, register};
use acacia_project::play_plan::InstanceView;

/// The longest a machine under load takes to start the games of a plan and
/// connect them.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(120);

/// A client without Rust scripts runs in the prebuilt child, which has every
/// default build feature. This project turns one off, so its client gets an
/// image of its own with the packages named here.
const MANIFEST: &str = r#"
[project]
name = "net-preset-test"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-cs", "acacia-networking"]
[build.features]
gamepad = false
"#;

/// Starts the game its launch values ask for, and publishes the server it was
/// given and the number of games it is connected to.
const MATCH: &str = r#"
using Acacia.Engine;
using Acacia.Engine.Networking;
public sealed partial class Match : AcaciaScript, IStart, IUpdate, IOnDestroy {
    private const string Audience = "net-preset";
    private JoinTicketSigningKey? _key;
    private JoinTicketAuthenticator? _authenticator;
    private NetworkCredentials? _credentials;
    private int _peers = -1;

    public void Start() {
        LaunchValues.Publish("csharp.process", Environment.ProcessId.ToString());
        byte[] secret = Enumerable.Repeat((byte)7, JoinTicketSigningKey.SecretSize).ToArray();
        _key = JoinTicketSigningKey.FromBytes(1, secret);
        if (LaunchValues.TryGet("net.connect", out string server)) Join(_key, server);
        else Listen(_key);
    }

    private void Join(JoinTicketSigningKey key, string server) {
        LaunchValues.Publish("game.server", server);
        if (LaunchValues.TryGet("net.quic.trust", out string trust)) LaunchValues.Publish("game.trust", trust);
        using JoinTicketIssuer issuer = JoinTicketIssuer.Create(key, Audience);
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(60));
        _credentials = ticket.CreateCredentials();
        Network.StartClient(NetworkClientOptions.FromLaunch(_credentials));
    }

    private void Listen(JoinTicketSigningKey key) {
        _authenticator = JoinTicketAuthenticator.Create(key, new JoinTicketValidationOptions { Audience = Audience });
        NetworkServerOptions options = NetworkServerOptions.FromLaunch(_authenticator);
#if ACACIA_SERVER
        Network.StartServer(options);
#else
        Network.StartHost(options);
#endif
    }

    public void Update() {
        int peers = Network.Connections.Count;
        if (peers == _peers) return;
        _peers = peers;
        LaunchValues.Publish("game.peers", peers.ToString());
    }

    public void OnDestroy() {
        Network.Stop();
        _credentials?.Dispose();
        _authenticator?.Dispose();
        _key?.Dispose();
    }
}
"#;

/// Only the game that listens writes `Points`, from the number of games that
/// are connected to it. Every game publishes the points it has.
const SCORE: &str = r#"
using Acacia.Engine;
using Acacia.Engine.Networking;
[NetworkContract("NetPreset.Score")]
public sealed partial class Score : AcaciaScript, IUpdate {
    [Replicated] public int Points;
    private bool _tracked;
    private int _published;

    public void Update() {
        if (Network.IsServer) {
            if (!_tracked) NetworkInterest.Track(Node, System.Numerics.Vector3.Zero, NetworkVisibility.Always);
            _tracked = true;
            Points = 40 + Network.Connections.Count;
        }
        if (Points == _published) return;
        _published = Points;
        LaunchValues.Publish("game.points", Points.ToString());
    }
}
"#;

fn world() -> acacia_node::NodeFile {
    acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "66000000-0000-0000-0000-000000000000"
name = "net-preset"
format_version = {node_format}
[[node]]
id = "66000000-0000-0000-0000-000000000001"
name = "Match"
dimension = "general"
[node.scripts.Match]
[[node]]
id = "66000000-0000-0000-0000-000000000002"
name = "Score"
dimension = "general"
[node.scripts.Score]
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    ))
    .unwrap()
}

fn write_project(root: &Path) {
    acacia_project::cargo_workspace::write_default(root, &[]).unwrap();
    std::fs::write(root.join("acacia.toml"), MANIFEST).unwrap();
    write_managed_scripts(root, &[("Match.cs", MATCH), ("Score.cs", SCORE)]);
    write_import_manifest(root);
    for role in ROLES {
        share_target(root, role);
    }
}

/// Choose the plan networking offers as `name`, with one client and `bots`.
fn choose(session: &mut EditorSession, name: &str, bots: Option<u16>) {
    let plans = session.play_plans().unwrap();
    let offered = plans.iter().find(|plan| plan.name == name).unwrap();
    assert_eq!(offered.source, PlayPlanSource::Package(PACKAGE));
    let counts = PresetCounts {
        servers: None,
        clients: Some(1),
        bots,
    };
    session.choose_play_plan(name, counts).unwrap();
}

/// Each game of Play as its name, its connections and its points. A game that
/// has not published one of the numbers has an empty text for it.
fn standings(session: &EditorSession) -> Vec<[String; 3]> {
    let games = session.play_instances().into_iter().enumerate();
    games
        .map(|(index, game)| {
            let mut values = published_values(session, index);
            let mut number = |key| values.remove(key).unwrap_or_default();
            [game.name, number("game.peers"), number("game.points")]
        })
        .collect()
}

/// Play the chosen plan until its games stand as `expected`. The first game is
/// the one that listens. Returns the processes the games run in.
fn play_until(session: &mut EditorSession, expected: &[[&str; 3]]) -> Vec<String> {
    session.enter_play_mode().unwrap();
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    while standings(session) != expected {
        assert!(
            Instant::now() < deadline,
            "{:?} {:#?}",
            standings(session),
            session.snapshot().console_entries
        );
        session.step_play_mode(1).unwrap();
    }

    let listening = published_values(session, 0);
    let address = &listening["net.bound.quic"];
    let port = address.strip_prefix("quic://127.0.0.1:").unwrap();
    assert_ne!(port.parse::<u16>().unwrap(), 0);
    let trust = format!("pin:{}", listening["net.quic.pin"]);
    for (index, [name, ..]) in expected.iter().enumerate().skip(1) {
        let connected = published_values(session, index);
        assert_eq!(connected["game.server"], *address, "{name}");
        assert_eq!(connected["game.trust"], trust, "{name}");
    }

    let processes: Vec<_> = (0..expected.len())
        .map(|index| published_values(session, index)["csharp.process"].clone())
        .collect();
    let mut different = processes.clone();
    different.sort();
    different.dedup();
    assert_eq!(different.len(), expected.len(), "{processes:?}");
    assert!(processes.iter().all(|process| is_running(process)), "{processes:?}");
    processes
}

/// Leave Play, and find that each of `processes` ended and the Console holds no
/// error.
fn stop(session: &mut EditorSession, processes: &[String]) {
    session.exit_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Stopped);
    assert!(!processes.iter().any(|process| is_running(process)), "{processes:?}");
    let console = session.snapshot().console_entries;
    assert!(
        console.iter().all(|entry| entry.level != ConsoleLevel::Error),
        "{console:#?}"
    );
}

/// The role and the view of each game of Play.
fn kinds(session: &EditorSession) -> Vec<(RuntimeRole, InstanceView)> {
    let games = session.play_instances().into_iter();
    games.map(|game| (game.role, game.view)).collect()
}

#[test]
#[ignore = "builds the Play images of both roles and managed scripts, and boots CoreCLR in five children"]
fn the_plans_of_networking_connect_their_games() {
    ensure_editor_registry_with(register);
    let temp = tempfile::tempdir().unwrap();
    let root: PathBuf = temp.path().canonicalize().unwrap();
    write_project(&root);
    for role in ROLES {
        build_managed_scripts(&root, role);
        build_image(&root, role);
    }
    let mut session = open_session(&root, "assets/worlds/match.acacia", world());

    choose(&mut session, "Server + clients", Some(1));
    let expected = [["server", "2", "42"], ["client", "1", "42"], ["bot", "1", "42"]];
    let processes = play_until(&mut session, &expected);
    assert_eq!(
        kinds(&session),
        [
            (RuntimeRole::Server, InstanceView::Headless),
            (RuntimeRole::Client, InstanceView::Window),
            (RuntimeRole::Client, InstanceView::Headless),
        ]
    );
    stop(&mut session, &processes);

    choose(&mut session, "Host + clients", None);
    let processes = play_until(&mut session, &[["host", "1", "41"], ["client", "1", "41"]]);
    assert_eq!(kinds(&session), [(RuntimeRole::Client, InstanceView::Window); 2]);
    stop(&mut session, &processes);
}
