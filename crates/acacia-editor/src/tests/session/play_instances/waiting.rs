//! Games that refer to what another one publishes: when each starts, and
//! when its waiting ends Play.

use std::time::Duration;

use acacia_project::play_plan::{LaunchReference, ReferenceSource};

use crate::play::PlayLaunchValue;
use crate::session::PlayAwaitedValue;

use super::super::waiting::awaited_value;
use super::*;

use PlaySessionState::Starting;

const ADDRESS: &str = "net.address";

fn awaited(instance: &str, key: &str) -> PlayAwaitedValue {
    PlayAwaitedValue {
        instance: instance.to_owned(),
        key: key.to_owned(),
    }
}

/// What each game waits for, as the snapshot says it.
fn waits(play: &Play) -> Vec<Vec<PlayAwaitedValue>> {
    let games = play.session.snapshot().play_instances;
    games.into_iter().map(|game| game.waits_for).collect()
}

/// A game that waits for the address of the server.
fn joining() -> Game {
    Game::given("net.connect", "{server:net.address}")
}

#[test]
fn a_chain_starts_each_game_once_the_one_before_it_published() {
    let mut play = Play::with([
        joining(),
        Game::given("net.seed", "seed-{bot:net.seed}"),
        Game::default(),
    ]);

    play.enter().unwrap();
    assert_eq!(play.calls(), [entered(2, "")]);
    assert_eq!(play.session.play_session_state(), Playing);
    assert_eq!(play.states(), [Starting, Starting, Playing]);
    assert_eq!(play.session.focused_play_instance(), Some(2));
    assert_eq!(
        waits(&play),
        [
            vec![awaited("server", ADDRESS)],
            vec![awaited("bot", "net.seed")],
            vec![]
        ]
    );
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    assert_eq!(play.calls(), ["2 set_viewport 640x480 focused"]);

    play.step().unwrap();
    assert_eq!(play.calls(), ["2 step 1"]);

    play.publish(2, "net.seed", "7");
    play.step().unwrap();
    assert_eq!(play.calls()[1..], [entered(1, " net.seed=seed-7")]);
    assert_eq!(play.states(), [Starting, Playing, Playing]);
    assert_eq!(waits(&play), [vec![awaited("server", ADDRESS)], vec![], vec![]]);

    play.publish(1, ADDRESS, "::1");
    play.step().unwrap();
    assert_eq!(
        play.calls(),
        [
            "1 step 1".to_owned(),
            "2 step 1".to_owned(),
            entered(0, " net.connect=::1")
        ]
    );
    assert_eq!(play.states(), [Playing, Playing, Playing]);
    assert!(waits(&play).iter().all(Vec::is_empty));

    play.step().unwrap();
    assert_eq!(play.calls(), ["0 step 1", "1 step 1", "2 step 1"]);
}

#[test]
fn one_value_starts_all_that_wait_for_it_in_the_order_of_the_plan() {
    let mut play = Play::with([joining(), Game::default(), joining()]);
    play.enter().unwrap();
    assert_eq!(play.calls(), [entered(1, "")]);

    play.publish(1, ADDRESS, "::1");
    play.step().unwrap();

    let connect = " net.connect=::1";
    assert_eq!(play.calls_to("enter"), [entered(0, connect), entered(2, connect)]);
}

#[test]
fn games_that_wait_for_nothing_start_at_once_beside_one_that_does() {
    let mut play = Play::with([Game::default(), joining(), Game::default()]);
    play.change(1, |game| *game = Game::given("net.connect", "{client:net.address}"));

    play.enter().unwrap();

    assert_eq!(play.calls(), [entered(0, ""), entered(2, "")]);
    assert_eq!(play.states(), [Playing, Starting, Playing]);
}

#[test]
fn a_game_starts_once_every_value_it_refers_to_is_there() {
    let mut play = Play::with([
        Game {
            launch_values: vec![
                PlayLaunchValue::new("net.connect", "{server:net.address}"),
                PlayLaunchValue::new("net.token", "{bot:net.token}"),
            ],
            ..Game::default()
        },
        Game::default(),
        Game::default(),
    ]);
    play.enter().unwrap();
    assert_eq!(
        waits(&play)[0],
        [awaited("server", ADDRESS), awaited("bot", "net.token")]
    );

    play.publish(2, "net.token", "t");
    play.step().unwrap();
    assert_eq!(waits(&play)[0], [awaited("server", ADDRESS)]);
    play.calls();

    play.publish(1, ADDRESS, "::1");
    play.step().unwrap();
    assert_eq!(play.calls_to("enter"), [entered(0, " net.connect=::1 net.token=t")]);
}

#[test]
fn a_value_published_as_the_game_enters_counts_in_the_next_step() {
    let mut play = Play::with([joining(), Game::default()]);
    play.publish(1, ADDRESS, "::1");
    play.enter().unwrap();
    assert_eq!(play.states(), [Starting, Playing]);

    play.step().unwrap();

    assert_eq!(play.states(), [Playing, Playing]);
}

#[test]
fn a_value_of_a_game_that_ended_still_starts_another() {
    let mut play = Play::with([Game::default(), Game::looping(), joining()]);
    play.enter().unwrap();
    play.publish(1, ADDRESS, "::1");

    play.end(1, End::Crashed).unwrap_err();

    assert_eq!(play.states(), [Playing, Failed, Playing]);
    assert_eq!(play.session.play_session_state(), Playing);
}

#[test]
fn a_wait_of_more_than_thirty_seconds_ends_play() {
    let mut play = Play::with([joining(), Game::default(), Game::default()]);
    play.enter().unwrap();
    play.session.pass_playing_time(Duration::from_secs(29));
    play.step().unwrap();
    play.calls();

    play.session.pass_playing_time(Duration::from_secs(2));
    let failure = play.step().unwrap_err();

    assert_eq!(
        failure.to_string(),
        "client: Start failed: waits for 'net.address' of 'server', which did not publish it within 30 seconds"
    );
    assert_eq!(play.session.play_session_state(), Failed);
    assert_eq!(
        play.calls(),
        ["1 step 1", "2 step 1", "1 exit", "2 exit", "1 dropped", "2 dropped"]
    );
    let snapshot = play.session.snapshot();
    assert_eq!(snapshot.play_session_state, Failed);
    assert!(snapshot.play_instances.is_empty());

    play.enter().unwrap();
    play.step().unwrap();
    assert_eq!(play.states(), [Starting, Playing, Playing], "the time starts over");
}

#[test]
fn games_that_all_started_have_no_time_to_run_out_of() {
    let mut play = Play::running([Game::default(), Game::default()]);

    play.session.pass_playing_time(Duration::from_secs(60));

    play.step().unwrap();
}

#[test]
fn the_time_play_is_paused_does_not_count_as_waiting() {
    let mut play = Play::with([joining(), Game::default()]);
    play.enter().unwrap();
    play.session.pass_playing_time(Duration::from_secs(20));

    play.session.pause_play_mode().unwrap();
    play.session.pass_playing_time(Duration::from_secs(60));
    play.step().unwrap();
    play.session.pass_playing_time(Duration::from_secs(60));
    play.step().unwrap();
    play.session.resume_play_mode().unwrap();
    assert_eq!(play.session.play_session_state(), Playing);

    play.session.pass_playing_time(Duration::from_secs(9));
    play.step().unwrap();
    play.session.pass_playing_time(Duration::from_secs(2));
    play.step().unwrap_err();
}

#[test]
fn a_game_that_starts_while_play_is_paused_holds_still_with_the_others() {
    let mut play = Play::with([joining(), Game::default()]);
    play.enter().unwrap();
    play.session.pause_play_mode().unwrap();
    assert_eq!(play.states(), [Starting, Paused]);
    play.publish(1, ADDRESS, "::1");

    play.step().unwrap();

    assert_eq!(play.states(), [Paused, Paused]);
    play.session.resume_play_mode().unwrap();
    assert_eq!(play.states(), [Playing, Playing]);
}

#[test]
fn a_game_that_ends_before_it_published_what_another_waits_for_ends_play() {
    let mut play = Play::with([Game::default(), Game::default(), joining()]);
    play.enter().unwrap();
    play.calls();

    let failure = play.end(1, End::Crashed).unwrap_err();

    assert_eq!(
        failure.to_string(),
        "server: Play failed: server ended; \
         bot: Start failed: waits for 'net.address' of 'server', which ended before it published it"
    );
    assert_eq!(play.session.play_session_state(), Failed);
    assert_eq!(
        play.calls(),
        ["0 step 1", "1 step 1", "0 exit", "1 dropped", "2 dropped"]
    );
}

#[test]
fn the_end_of_an_essential_game_starts_no_other() {
    let mut play = Play::with([Game::looping(), Game::looping(), joining()]);
    play.enter().unwrap();
    play.publish(1, ADDRESS, "::1");
    play.calls();

    play.end(0, End::Crashed).unwrap_err();

    assert!(play.calls_to("enter").is_empty());
    assert_eq!(play.session.play_session_state(), Failed);
}

#[test]
fn a_game_that_refuses_to_start_late_ends_play() {
    let mut play = Play::with([
        Game {
            refuses: vec!["enter"],
            ..joining()
        },
        Game::default(),
        joining(),
    ]);
    play.enter().unwrap();
    play.publish(1, ADDRESS, "hunter2");
    play.calls();

    let failure = play.step().unwrap_err();

    assert_eq!(blamed(Err(failure)), ["client"]);
    assert_eq!(play.session.play_session_state(), Failed);
    assert_eq!(
        play.calls(),
        [
            "1 step 1",
            "0 enter instance.name=client instance.view=window net.connect=hunter2",
            "1 exit",
            "1 dropped",
            "2 dropped",
        ]
    );
    assert_eq!(handed_over(&mut play), [failed_load(0).asset_id]);
}

#[test]
fn play_ends_before_every_game_has_started() {
    let mut play = Play::with([joining(), Game::default()]);
    play.enter().unwrap();
    play.calls();

    play.session.exit_play_mode().unwrap();

    assert_eq!(play.calls(), ["1 exit", "1 dropped"]);
    assert_eq!(play.session.play_session_state(), Stopped);
    play.enter().unwrap();
    assert_eq!(play.states(), [Starting, Playing]);
}

#[test]
fn a_game_that_waits_hears_nothing_and_takes_no_focus() {
    let mut play = Play::with([joining(), Game::default()]);
    play.enter().unwrap();
    play.calls();

    assert!(matches!(
        play.session.focus_play_instance(0),
        Err(SessionPlayError::NoRunningInstance(0))
    ));
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.session
        .set_play_key_labels(vec![("KeyQ".to_owned(), "A".to_owned())])
        .unwrap();
    play.session.pause_play_mode().unwrap();
    play.session.resume_play_mode().unwrap();

    assert!(play.calls().iter().all(|call| call.starts_with('1')));
}

#[test]
fn the_focus_moves_to_the_first_game_that_shows_frames() {
    let mut play = Play::with([
        Game {
            presents: true,
            ..joining()
        },
        Game {
            headless: true,
            ..Game::default()
        },
    ]);
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.enter().unwrap();
    assert_eq!(play.session.focused_play_instance(), Some(1));
    play.publish(1, ADDRESS, "::1");

    play.step().unwrap();

    assert_eq!(play.session.focused_play_instance(), Some(0));
    assert!(play.session.play_frames().is_some());
    let snapshot = play.session.snapshot();
    assert_eq!(snapshot.play_focus, Some(0));
    play.session.focus_play_instance(1).unwrap();
    play.step().unwrap();
    assert_eq!(play.session.focused_play_instance(), Some(1), "the user's choice stays");
}

#[test]
fn the_focus_stays_on_a_game_that_shows_frames_when_another_starts() {
    let mut play = Play::with([
        Game {
            presents: true,
            ..joining()
        },
        Game::presenting(),
    ]);
    play.enter().unwrap();
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.publish(1, ADDRESS, "::1");
    play.calls();

    play.step().unwrap();

    assert_eq!(play.session.focused_play_instance(), Some(1));
    assert_eq!(play.calls_to("set_viewport"), ["0 set_viewport 640x480"]);
}

#[test]
fn the_snapshot_lists_the_games_of_play_in_each_state() {
    let mut play = Play::with([
        joining(),
        Game {
            role: RuntimeRole::Server,
            ..Game::default()
        },
    ]);
    let before = play.session.snapshot();
    assert!(before.play_instances.is_empty());
    assert_eq!(before.play_focus, None);

    play.enter().unwrap();
    play.step().unwrap();
    let client = PlayInstanceStatus {
        waits_for: vec![awaited("server", ADDRESS)],
        ..status("client", Starting, 0)
    };
    let server = PlayInstanceStatus {
        role: RuntimeRole::Server,
        view: InstanceView::Headless,
        ..status("server", Playing, 1)
    };
    let waiting = play.session.snapshot();
    assert_eq!(waiting.play_instances, [client.clone(), server.clone()]);
    assert_eq!(waiting.play_focus, Some(1));

    play.session.pause_play_mode().unwrap();
    let paused = play.session.snapshot().play_instances;
    assert_eq!(
        paused,
        [
            client,
            PlayInstanceStatus {
                state: Paused,
                ..server
            }
        ]
    );

    play.session.exit_play_mode().unwrap();
    assert!(play.session.snapshot().play_instances.is_empty());
    assert_eq!(play.session.snapshot().play_focus, None);
}

#[test]
fn a_published_value_shows_in_no_text_of_the_session() {
    let mut play = Play::with([
        Game::given("net.connect", "{server:net.token}{bot:net.address}"),
        Game::default(),
        Game::given("net.token", "{server:net.token}"),
    ]);
    play.enter().unwrap();
    play.publish(1, "net.token", "hunter2");
    play.step().unwrap();
    assert_eq!(play.states(), [Starting, Playing, Playing]);
    // The fake games' own list of calls spells what each was given, and this
    // empties it: whatever still shows the value is the editor's.
    assert_eq!(play.calls_to("enter").last(), Some(&entered(2, " net.token=hunter2")));
    let waiting = format!("{:?}{:?}", play.session.snapshot(), play.session);

    let failure = play.end(2, End::Crashed).unwrap_err();

    let ended = format!("{failure} {failure:?}{:?}{:?}", play.session.snapshot(), play.session);
    assert!(ended.contains("waits for 'net.address' of 'bot'"), "{ended}");
    assert!(!waiting.contains("hunter2"), "a waiting game shows the value");
    assert!(!ended.contains("hunter2"), "the end of Play shows the value");
}

#[test]
fn a_reference_to_the_session_is_named_as_plans_write_it() {
    let reference = LaunchReference {
        source: ReferenceSource::Session,
        key: "web.url".to_owned(),
    };

    assert_eq!(awaited_value(reference), awaited("session", "web.url"));
}
