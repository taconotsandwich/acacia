//! The game an inspection route asks: the one the request names, or without a
//! name the one with the focus.

use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostValue};
use acacia_inspection::PlaySessionId;

use crate::host::EditorHost;

use super::*;

const SESSION: &str = "Acacia.Editor.Session.Play.Session";
const INSPECT: &str = "Acacia.Editor.Session.Play.Inspect";
const COMMAND: &str = "Acacia.Editor.Session.Play.Command";

/// A request that holds all `route` needs beside the game's name.
fn request(route: &str, session: PlaySessionId) -> EditorHostRequest {
    let request = EditorHostRequest::new(route);
    if route == SESSION {
        return request;
    }
    let request = request
        .with_argument("session", session.to_string().into())
        .with_argument("domain", "fixture".into());
    if route == COMMAND {
        request.with_argument("command", "".into())
    } else {
        request
    }
}

fn ask(play: &mut Play, request: EditorHostRequest) -> Result<EditorHostValue, EditorHostError> {
    let answer = EditorHost::new().dispatch(&mut play.session, request);
    match answer.error {
        Some(error) => Err(error),
        None => Ok(answer.value.expect("an inspection route answers with a value")),
    }
}

/// The session the route names for the game `instance`.
fn session_of(play: &mut Play, instance: Option<EditorHostValue>) -> Option<String> {
    let mut request = EditorHostRequest::new(SESSION);
    if let Some(instance) = instance {
        request = request.with_argument("instance", instance);
    }
    let EditorHostValue::Object(answer) = ask(play, request).unwrap() else {
        panic!("the route answers with an object");
    };
    answer["session"].as_str().map(str::to_owned)
}

fn running_session(play: &Play, index: usize) -> Option<String> {
    play.inspection_session(index).map(|session| session.to_string())
}

#[test]
fn a_route_asks_the_game_it_names_and_leaves_the_focus_alone() {
    let mut play = Play::running([Game::default(), Game::default(), Game::default()]);

    for (index, name) in NAMES.into_iter().enumerate() {
        let session = play.inspection_session(index).unwrap();
        assert_eq!(session_of(&mut play, Some(name.into())), Some(session.to_string()));
        for (route, call) in [(INSPECT, "inspect"), (COMMAND, "inspection_command")] {
            let named = request(route, session).with_argument("instance", name.into());
            ask(&mut play, named).unwrap();
            assert_eq!(play.calls(), [format!("{index} {call}")]);
        }
    }
    assert_eq!(play.session.focused_play_instance(), Some(0));
}

#[test]
fn a_route_without_a_name_asks_the_game_with_the_focus() {
    let mut play = Play::running([Game::default(), Game::default()]);

    for index in [0, 1] {
        play.session.focus_play_instance(index).unwrap();
        play.calls();
        let expected = running_session(&play, index);
        assert_eq!(session_of(&mut play, None), expected);
        assert_eq!(
            session_of(&mut play, Some(EditorHostValue::Null)),
            expected,
            "null leaves the name out"
        );
        let session = play.inspection_session(index).unwrap();
        for (route, call) in [(INSPECT, "inspect"), (COMMAND, "inspection_command")] {
            ask(&mut play, request(route, session)).unwrap();
            assert_eq!(play.calls(), [format!("{index} {call}")]);
        }
    }
}

#[test]
fn a_name_no_running_game_has_is_refused_with_the_games_that_run() {
    let mut play = Play::running([Game::default(), Game::default(), Game::default()]);
    let session = play.inspection_session(2).unwrap();
    play.end(2, End::Crashed).unwrap_err();
    play.calls();

    for name in ["bot", "judge"] {
        for route in [SESSION, INSPECT, COMMAND] {
            let named = request(route, session).with_argument("instance", name.into());
            let refusal = ask(&mut play, named).unwrap_err();
            assert_eq!(refusal.kind, EditorHostErrorKind::State, "{route}");
            assert_eq!(
                refusal.message,
                format!("Play has no running game '{name}'; the games that run are: client, server"),
                "{route}"
            );
        }
    }
    assert!(play.calls().is_empty(), "no game is asked");
}

#[test]
fn a_name_that_is_no_text_is_the_callers_mistake() {
    let mut play = Play::running([Game::default()]);
    let session = play.inspection_session(0).unwrap();

    for route in [SESSION, INSPECT, COMMAND] {
        let named = request(route, session).with_argument("instance", 1_u64.into());
        let refusal = ask(&mut play, named).unwrap_err();
        assert_eq!(refusal.kind, EditorHostErrorKind::InvalidArguments);
        assert_eq!(
            refusal.message,
            format!("Route '{route}' requires 'instance' to be the name of a running game.")
        );
    }
    assert!(play.calls().is_empty(), "no game is asked");
}

#[test]
fn outside_play_a_named_game_is_refused_and_no_name_finds_no_session() {
    let mut play = Play::running([Game::default(), Game::default()]);
    let session = play.inspection_session(1).unwrap();
    play.session.exit_play_mode().unwrap();
    play.calls();

    for route in [SESSION, INSPECT, COMMAND] {
        let named = request(route, session).with_argument("instance", "server".into());
        let refusal = ask(&mut play, named).unwrap_err();
        assert_eq!(refusal.kind, EditorHostErrorKind::State);
        assert_eq!(refusal.message, "No active play session.");
    }
    assert_eq!(session_of(&mut play, None), None);
    assert!(play.calls().is_empty(), "no game is asked");
}
