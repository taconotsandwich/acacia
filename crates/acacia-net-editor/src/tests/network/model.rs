use std::cell::{Cell, RefCell};
use std::time::Duration;

use acacia_editor_protocol::routes::api;
use acacia_net::inspection::{NetInspection, NetLinkConditionsSnapshot, NetStatsSnapshot};

use super::*;
use crate::network::play::{FakeGame, FakePlay, routes, server_and_client, session};

const NO_PLAY: &str = "Start Play to see the network session of each game.";
const REFUSAL: &str = "acacia.net could not answer: `net.sim.latency` needs less, such as `100`";

/// A model over a Play, whose clock moves a second with each capture.
struct Fixture {
    play: RefCell<FakePlay>,
    model: NetworkModel,
    now: Cell<Instant>,
}

impl Fixture {
    /// A fixture whose model has captured `games` once.
    fn new(games: Vec<FakeGame>) -> Self {
        let mut fixture = Self {
            play: RefCell::new(FakePlay::new(games)),
            model: NetworkModel::default(),
            now: Cell::new(Instant::now()),
        };
        fixture.refresh();
        fixture
    }

    /// Capture the games of a Play that changed since the last capture.
    fn refresh_changed(&mut self) {
        self.model.play_changed();
        self.refresh();
    }

    fn refresh(&mut self) {
        let now = &self.now;
        self.model
            .refresh(&routes(&self.play), &|| {
                now.set(now.get() + Duration::from_secs(1));
                now.get()
            })
            .unwrap();
    }

    fn apply(&mut self) {
        self.model.apply(&routes(&self.play));
    }

    fn view(&self) -> NetworkView {
        self.model.view()
    }

    fn link(&self) -> LinkView {
        self.view().link.expect("a game has a session")
    }

    /// The note beside each field and whether it is a refusal.
    fn notes(&self) -> [(String, bool); 3] {
        self.link().fields.map(|field| (field.note, field.refused))
    }

    fn row(&self, name: &str) -> GameRow {
        let rows = self.view().games;
        rows.into_iter()
            .find(|row| row.name == name)
            .expect("a row of the game")
    }

    fn simulated(&self, name: &str) -> NetLinkConditionsSnapshot {
        self.play.borrow_mut().game(name).inspection().link_conditions
    }
}

fn answer(game: &str, text: &str, refused: bool) -> LinkAnswer {
    LinkAnswer {
        game: game.to_owned(),
        text: text.to_owned(),
        refused,
    }
}

const FORMS: [&str; 3] = [
    "a whole number of milliseconds from 0 to 10000",
    "a whole number of milliseconds from 0 to 10000",
    "a percentage from 0 to below 100",
];

fn no_refusals() -> [(String, bool); 3] {
    FORMS.map(|form| (form.to_owned(), false))
}

/// The routes a refresh asks, each with the game it names.
fn asked(fixture: &mut Fixture) -> Vec<(String, String)> {
    fixture.play.borrow_mut().asked();
    fixture.refresh();
    fixture.play.borrow_mut().asked()
}

fn each(routes: &[(&str, &str)]) -> Vec<(String, String)> {
    routes
        .iter()
        .map(|(route, game)| ((*route).to_owned(), (*game).to_owned()))
        .collect()
}

const MODE: &str = api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE;
const SNAPSHOT: &str = api::EDITOR_SESSION_SNAPSHOT;
const SESSION: &str = api::EDITOR_SESSION_PLAY_SESSION;
const INSPECT: &str = api::EDITOR_SESSION_PLAY_INSPECT;

#[test]
fn the_games_are_listed_once_for_as_long_as_play_does_not_change() {
    let mut fixture = Fixture::new(server_and_client());
    let captures = [(INSPECT, "server"), (INSPECT, "client")];
    assert_eq!(asked(&mut fixture), each(&captures));
    fixture.play.borrow_mut().game("server").state = "Paused";
    assert_eq!(asked(&mut fixture), each(&captures));

    fixture.model.play_changed();

    assert_eq!(
        asked(&mut fixture),
        each(&[
            (MODE, ""),
            (SNAPSHOT, ""),
            (SESSION, "server"),
            (INSPECT, "server"),
            (SESSION, "client"),
            (INSPECT, "client"),
        ])
    );
    assert_eq!(asked(&mut fixture), each(&captures));
}

#[test]
fn the_games_are_listed_until_each_has_started() {
    let mut games = server_and_client();
    games[1].state = "Starting";
    let mut fixture = Fixture::new(games);
    let listed = [(MODE, ""), (SNAPSHOT, ""), (SESSION, "server"), (INSPECT, "server")];
    assert_eq!(asked(&mut fixture), each(&listed));

    fixture.play.borrow_mut().game("client").state = "Playing";
    fixture.play.borrow_mut().game("client").play = None;
    let mut asked_client = listed.to_vec();
    asked_client.push((SESSION, "client"));
    assert_eq!(asked(&mut fixture), each(&asked_client));
    assert_eq!(asked(&mut fixture), each(&asked_client), "it cannot be inspected yet");

    fixture.play.borrow_mut().game("client").play = Some("first");
    asked_client.push((INSPECT, "client"));
    assert_eq!(asked(&mut fixture), each(&asked_client));
    assert_eq!(asked(&mut fixture), each(&[(INSPECT, "server"), (INSPECT, "client")]));
}

#[test]
fn a_game_that_ends_by_itself_is_looked_up_and_then_left_alone() {
    for (state, says) in [
        ("Stopped", "does not run (stopped)"),
        ("Failed", "does not run (failed)"),
    ] {
        let mut fixture = Fixture::new(server_and_client());
        fixture.play.borrow_mut().game("client").state = state;
        fixture.refresh();
        assert_eq!(
            fixture.row("client").state,
            "gave no answer: Play has no running game 'client'"
        );

        assert_eq!(
            asked(&mut fixture),
            each(&[(MODE, ""), (SNAPSHOT, ""), (SESSION, "server"), (INSPECT, "server")])
        );
        assert_eq!(fixture.row("client").state, says);
        assert_eq!(asked(&mut fixture), each(&[(INSPECT, "server")]));
        assert_eq!(fixture.row("client").state, says);
    }
}

#[test]
fn without_play_the_window_says_so_and_asks_only_whether_it_plays() {
    let mut fixture = Fixture::new(Vec::new());
    fixture.play.borrow_mut().mode = "Edit";
    fixture.model.play_changed();

    assert_eq!(asked(&mut fixture), each(&[(MODE, "")]));

    assert_eq!(
        fixture.view(),
        NetworkView {
            note: NO_PLAY.to_owned(),
            games: Vec::new(),
            details: None,
            link: None,
        }
    );
    assert_eq!(asked(&mut fixture), [], "Play has not started since");
}

#[test]
fn each_running_game_has_a_row() {
    let mut games = server_and_client();
    games[0].inspection().connected_peers = 1;
    games[1].inspection().link_conditions = NetLinkConditionsSnapshot {
        latency_ms: 50,
        jitter_ms: 20,
        loss_percent: 2.0,
    };
    games[1].inspection().engine_events_dropped = 3;
    games[1].state = "Paused";
    let fixture = Fixture::new(games);

    let view = fixture.view();

    assert_eq!(view.note, "");
    assert_eq!(
        view.games,
        [
            GameRow {
                name: "server".to_owned(),
                role: "Server",
                state: "Listening".to_owned(),
                peers: "1".to_owned(),
                received: "-".to_owned(),
                sent: "-".to_owned(),
                link: "not simulated".to_owned(),
                chosen: true,
                trouble: false,
            },
            GameRow {
                name: "client".to_owned(),
                role: "Client",
                state: "Running".to_owned(),
                peers: "0".to_owned(),
                received: "-".to_owned(),
                sent: "-".to_owned(),
                link: "50 ms ± 20 ms, 2 % loss".to_owned(),
                chosen: false,
                trouble: true,
            },
        ]
    );
}

#[test]
fn a_game_without_a_session_says_why() {
    type Change = fn(&mut FakeGame);
    let cases: [(Change, &str); 9] = [
        (|game| game.state = "Starting", "does not run (starting)"),
        (
            |game| {
                game.state = "Starting";
                game.waits_for = vec!["server", "host"];
            },
            "does not run (waits for server)",
        ),
        (|game| game.state = "Failed", "does not run (failed)"),
        (
            |game| game.unavailable = Some(("unknown_domain", "no provider")),
            "runs without networking",
        ),
        (|game| game.records.clear(), "has no network session"),
        (|game| game.inspection().has_session = false, "has no network session"),
        (
            |game| game.unavailable = Some(("provider_failed", "the capture broke.")),
            "gave no answer: the capture broke",
        ),
        (|game| game.play = None, "gave no answer: it cannot be inspected yet"),
        (
            |game| game.unavailable = Some(("timed_out", "no reply in time")),
            "gave no answer: no reply in time",
        ),
    ];
    for (change, text) in cases {
        let mut game = FakeGame::playing("bot", NetInspection::default());
        game.inspection().has_session = true;
        change(&mut game);
        let view = Fixture::new(vec![game]).view();

        assert_eq!(view.note, format!("bot {text}."));
        assert_eq!(
            view.games,
            [GameRow {
                name: "bot".to_owned(),
                role: "-",
                state: text.to_owned(),
                peers: "-".to_owned(),
                received: "-".to_owned(),
                sent: "-".to_owned(),
                link: "-".to_owned(),
                chosen: true,
                trouble: false,
            }]
        );
        assert_eq!(view.details, None, "{text}");
        assert_eq!(view.link, None, "{text}");
    }
}

#[test]
fn a_session_that_does_not_run_says_so_and_keeps_its_row() {
    let stopped = session(NetSessionRoleSnapshot::Offline, NetSessionStateSnapshot::Stopped);
    let view = Fixture::new(vec![FakeGame::playing("bot", stopped)]).view();

    assert_eq!(view.note, "The network session of bot does not run.");
    assert_eq!(
        (view.games[0].role, view.games[0].state.as_str()),
        ("Offline", "Stopped")
    );
    assert!(view.details.is_some());
}

#[test]
fn each_role_and_state_has_a_name() {
    use NetSessionRoleSnapshot as Role;
    use NetSessionStateSnapshot as State;

    for (is, name) in [
        (Role::Offline, "Offline"),
        (Role::Client, "Client"),
        (Role::Server, "Server"),
        (Role::Host, "Host"),
    ] {
        assert_eq!(role(is), name);
    }
    for (is, name) in [
        (State::Stopped, "Stopped"),
        (State::Starting, "Starting"),
        (State::Connecting, "Connecting"),
        (State::Listening, "Listening"),
        (State::Running, "Running"),
        (State::Stopping, "Stopping"),
    ] {
        assert_eq!(state(is), name);
    }
}

#[test]
fn a_row_opens_to_the_connections_and_counters_of_its_game() {
    let mut games = server_and_client();
    games[1].inspection().connections = vec![
        NetConnectionSnapshot {
            id: 1,
            address: "127.0.0.1:7777".parse().unwrap(),
            transport: Some(NetTransportKindSnapshot::Quic),
        },
        NetConnectionSnapshot {
            id: 2,
            address: "[::1]:80".parse().unwrap(),
            transport: Some(NetTransportKindSnapshot::WebSocket),
        },
        NetConnectionSnapshot {
            id: 3,
            address: "127.0.0.1:2".parse().unwrap(),
            transport: None,
        },
    ];
    games[1].inspection().stats = Some(NetStatsSnapshot {
        frame_decode_errors: 2,
        frames_sent: 9,
        ..NetStatsSnapshot::default()
    });
    let mut fixture = Fixture::new(games);
    let opened = |fixture: &Fixture| fixture.view().details.expect("the game has a session");
    assert_eq!(
        opened(&fixture),
        GameDetails {
            game: "server".to_owned(),
            connections: Vec::new(),
            counters: Vec::new(),
        }
    );

    fixture.model.choose("client");

    let row = |id: &str, address: &str, transport| ConnectionRow {
        id: id.to_owned(),
        address: address.to_owned(),
        transport,
    };
    assert_eq!(
        opened(&fixture),
        GameDetails {
            game: "client".to_owned(),
            connections: vec![
                row("1", "127.0.0.1:7777", "QUIC"),
                row("2", "[::1]:80", "WebSocket"),
                row("3", "127.0.0.1:2", "-"),
            ],
            counters: vec![
                Counter {
                    name: "Frame decode errors",
                    value: 2,
                    trouble: true,
                },
                Counter {
                    name: "Frames sent",
                    value: 9,
                    trouble: false,
                },
            ],
        }
    );
    assert_eq!(
        (fixture.row("server").chosen, fixture.row("client").chosen),
        (false, true)
    );
}

#[test]
fn a_chosen_game_that_left_play_gives_way_to_the_first() {
    let mut fixture = Fixture::new(server_and_client());
    fixture.model.choose("client");
    fixture.play.borrow_mut().games.pop();

    fixture.refresh_changed();

    assert!(fixture.row("server").chosen);
}

#[test]
fn rates_come_from_two_captures_of_the_same_session() {
    let mut fixture = Fixture::new(server_and_client());
    let count = |fixture: &Fixture, received, sent| fixture.play.borrow_mut().game("client").count(received, sent);
    let rates = |fixture: &Fixture| {
        let row = fixture.row("client");
        (row.received, row.sent)
    };
    let rate = |received: &str, sent: &str| (received.to_owned(), sent.to_owned());
    let none = rate("-", "-");
    assert_eq!(rates(&fixture), none);

    count(&fixture, 1_000, 4_000);
    fixture.refresh();
    assert_eq!(
        rates(&fixture),
        rate("500 B/s", "2.0 kB/s"),
        "the captures of a game are two seconds apart"
    );

    count(&fixture, 10, 20);
    fixture.refresh();
    assert_eq!(rates(&fixture), none, "the counters were set back");
    count(&fixture, 20, 40);
    fixture.refresh();
    assert_eq!(rates(&fixture), rate("5 B/s", "10 B/s"));

    fixture.play.borrow_mut().game("client").play = Some("second");
    count(&fixture, 5_000, 5_000);
    fixture.refresh_changed();
    assert_eq!(rates(&fixture), none, "the game started again");

    fixture.play.borrow_mut().game("client").unavailable = Some(("timed_out", "no reply"));
    fixture.refresh();
    fixture.play.borrow_mut().game("client").unavailable = None;
    fixture.refresh();
    assert_eq!(rates(&fixture), none, "the capture between them is missing");
}

#[test]
fn a_change_goes_to_the_chosen_game() {
    let mut fixture = Fixture::new(server_and_client());
    fixture.model.choose("client");
    assert_eq!(fixture.link().target, "Apply to client");
    fixture.model.type_link(LinkField::Latency, "40".to_owned());
    fixture.model.type_link(LinkField::Loss, "2.5".to_owned());
    fixture.play.borrow_mut().asked();

    fixture.apply();

    assert_eq!(fixture.play.borrow_mut().commanded(), ["client"]);
    assert_eq!(
        fixture.simulated("client"),
        NetLinkConditionsSnapshot {
            latency_ms: 40,
            jitter_ms: 0,
            loss_percent: 2.5,
        }
    );
    assert_eq!(
        fixture.link().answers,
        [answer("client", "40 ms ± 0 ms, 2.5 % loss", false)]
    );
    assert_eq!(
        fixture.row("client").link,
        "40 ms ± 0 ms, 2.5 % loss",
        "without another capture"
    );
    assert_eq!(fixture.row("server").link, "not simulated");
}

#[test]
fn a_change_goes_to_all_games_and_one_can_refuse_it() {
    let mut games = server_and_client();
    games.push(FakeGame::playing("bot", NetInspection::default()));
    games[1].refuses = Some(REFUSAL);
    let mut fixture = Fixture::new(games);
    fixture.model.toggle_all_games();
    let link = fixture.link();
    assert_eq!((link.target.as_str(), link.all_games), ("Apply to all games", true));
    fixture.model.type_link(LinkField::Latency, "10001".to_owned());
    fixture.play.borrow_mut().asked();

    fixture.apply();

    let refusal = "`net.sim.latency` needs less, such as `100`";
    assert_eq!(
        fixture.play.borrow_mut().commanded(),
        ["server", "client"],
        "a game without a session is not asked"
    );
    assert_eq!(
        fixture.link().answers,
        [
            answer("server", "10001 ms ± 0 ms, 0 % loss", false),
            answer("client", refusal, true),
        ]
    );
    assert_eq!(
        fixture.notes(),
        [
            (refusal.to_owned(), true),
            (FORMS[1].to_owned(), false),
            (FORMS[2].to_owned(), false),
        ]
    );
    assert_eq!(
        fixture.link().fields[0].text,
        "10001",
        "the refused value stays to be corrected"
    );

    fixture.model.toggle_all_games();
    assert_eq!(fixture.link().target, "Apply to server");
    fixture.apply();
    assert_eq!(fixture.play.borrow_mut().commanded(), ["server"]);
    assert_eq!(fixture.link().answers.len(), 1, "the earlier answers are gone");
    assert_eq!(fixture.notes(), no_refusals());
}

#[test]
fn a_field_without_a_number_asks_no_game() {
    let mut fixture = Fixture::new(server_and_client());
    fixture.apply();
    fixture.model.type_link(LinkField::Jitter, "slow".to_owned());
    fixture.play.borrow_mut().asked();

    fixture.apply();

    assert_eq!(fixture.play.borrow_mut().asked(), []);
    assert_eq!(fixture.link().answers, [], "the answer to the change before is gone");
    assert_eq!(
        fixture.notes()[1],
        (
            "`slow` is not a whole number of milliseconds from 0 to 10000".to_owned(),
            true
        )
    );
}

#[test]
fn a_common_link_fills_the_fields_and_is_simulated_at_once() {
    let mut fixture = Fixture::new(server_and_client());

    for (index, common) in COMMON_LINKS.iter().enumerate() {
        fixture.model.apply_common(index, &routes(&fixture.play));

        assert_eq!(fixture.simulated("server"), common.conditions, "{}", common.name);
        assert_eq!(
            fixture.link().fields.map(|field| field.text),
            [
                common.conditions.latency_ms.to_string(),
                common.conditions.jitter_ms.to_string(),
                common.conditions.loss_percent.to_string(),
            ]
        );
    }

    fixture.play.borrow_mut().asked();
    fixture.model.apply_common(COMMON_LINKS.len(), &routes(&fixture.play));
    assert_eq!(fixture.play.borrow_mut().asked(), [], "there is no such link");
}

#[test]
fn a_game_that_lost_its_session_answers_so() {
    let mut games = server_and_client();
    games[1].play = None;
    let mut fixture = Fixture::new(games);
    fixture.play.borrow_mut().game("server").records.clear();

    fixture.apply();

    assert_eq!(fixture.view().note, "server has no network session.");
    assert_eq!(fixture.view().link, None);
    assert_eq!(
        fixture.model.answers,
        [answer("server", "has no network session", true)]
    );
}

#[test]
fn the_answers_go_with_the_games() {
    let mut fixture = Fixture::new(server_and_client());
    fixture.play.borrow_mut().game("server").refuses = Some(REFUSAL);
    fixture.apply();
    fixture.refresh();
    assert_eq!(fixture.link().answers.len(), 1, "another capture leaves the answer");
    assert!(fixture.link().fields[0].refused);

    let games = std::mem::take(&mut fixture.play.borrow_mut().games);
    fixture.refresh_changed();
    assert_eq!(fixture.view().note, NO_PLAY);
    fixture.play.borrow_mut().games = games;
    fixture.refresh_changed();

    assert_eq!(fixture.link().answers, []);
    assert_eq!(fixture.notes(), no_refusals());
}

#[test]
fn a_change_without_games_asks_nothing() {
    let mut fixture = Fixture::new(Vec::new());
    fixture.play.borrow_mut().asked();

    fixture.apply();

    assert_eq!(fixture.play.borrow_mut().asked(), []);
}

#[test]
fn a_route_that_fails_or_answers_in_another_form_is_an_error() {
    let mut fixture = Fixture::new(server_and_client());
    fixture.model.play_changed();
    fixture.play.borrow_mut().broken = Some("the session is gone");
    let failed = fixture.model.refresh(&routes(&fixture.play), &Instant::now);
    assert_eq!(failed.unwrap_err().to_string(), "the session is gone");
    assert_eq!(fixture.view().games.len(), 2, "the last captures stay");

    let odd = fixture.model.refresh(&|_, _| Ok(serde_json::json!(5)), &Instant::now);
    let odd = odd.unwrap_err().to_string();
    let start = format!("Route '{MODE}' answered in another form: ");
    assert!(odd.starts_with(&start), "{odd}");
}
