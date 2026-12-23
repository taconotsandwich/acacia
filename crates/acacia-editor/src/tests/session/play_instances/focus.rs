//! What a person takes from one game to the next: the selection, as far as the
//! next game holds it, and nothing they were typing. And the focus given to a
//! game by its name.

use uuid::Uuid;

use crate::play::PlayComposition;

use super::*;

/// A node more than one game holds, and the open world does not.
const SHARED: Uuid = Uuid::from_u128(400);

/// Play with `games` running, whose world a panel shows.
fn shown(games: impl IntoIterator<Item = Game>) -> Play {
    let mut play = Play::running(games);
    play.session.set_play_world_view(Some(PlayWorldView::default()));
    play.step().unwrap();
    play.calls();
    play
}

fn select(play: &mut Play, ids: &[Uuid]) {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    play.session.select_nodes(&ids);
    assert_eq!(play.session.selected_node_ids(), ids);
}

#[test]
fn a_selected_node_the_next_game_holds_stays_selected() {
    let holding = || Game::holding([SHARED]);
    let mut play = shown([holding(), holding(), Game::default()]);
    select(&mut play, &[running_node(0), SHARED]);

    play.session.focus_play_instance(1).unwrap();

    assert_eq!(play.session.selected_node_ids(), [SHARED.to_string()]);
    assert_eq!(play.calls_to("snapshot_since"), ["1 snapshot_since"]);
    let snapshot = play.session.snapshot();
    assert_eq!(
        snapshot.selected_node_id,
        SHARED.to_string(),
        "it is the active one now"
    );
    assert_eq!(snapshot.play_focus, Some(1));

    play.end(1, End::Crashed).unwrap_err();
    assert_eq!(play.session.focused_play_instance(), Some(0));
    assert_eq!(
        play.session.selected_node_ids(),
        [SHARED.to_string()],
        "also when the focus leaves a game that ended"
    );

    play.session.focus_play_instance(2).unwrap();
    assert!(play.session.selected_node_ids().is_empty());
    play.session.focus_play_instance(0).unwrap();
    assert!(play.session.selected_node_ids().is_empty(), "nothing brings it back");
}

#[test]
fn a_node_of_the_open_world_is_looked_up_in_the_next_game_too() {
    let holding = || Game::holding([authored_node()]);
    let mut play = shown([holding(), holding(), Game::default()]);
    select(&mut play, &[authored_node()]);

    play.session.focus_play_instance(1).unwrap();
    assert_eq!(play.session.selected_node_ids(), [authored_node().to_string()]);

    play.session.focus_play_instance(2).unwrap();
    assert!(play.session.selected_node_ids().is_empty());
}

#[test]
fn the_inspector_stays_locked_to_a_node_the_next_game_holds() {
    let holding = || Game::holding([SHARED]);
    let mut play = shown([holding(), holding(), Game::default()]);
    select(&mut play, &[SHARED]);
    play.session.set_inspector_locked(true);
    play.session.select_nodes(&[]);
    assert!(play.session.selected_node_ids().is_empty());

    play.session.focus_play_instance(1).unwrap();
    let snapshot = play.session.snapshot();
    assert!(snapshot.inspector_locked);
    assert_eq!(snapshot.inspector_target_id, SHARED.to_string());

    play.session.focus_play_instance(2).unwrap();
    assert!(!play.session.snapshot().inspector_locked);
}

#[test]
fn a_game_that_does_not_show_its_world_takes_no_selection() {
    let mut play = shown([
        Game::holding([SHARED]),
        Game {
            refuses: vec!["snapshot_since"],
            ..Game::holding([SHARED])
        },
    ]);
    select(&mut play, &[SHARED]);

    play.session.focus_play_instance(1).unwrap();

    assert_eq!(play.session.focused_play_instance(), Some(1));
    assert!(play.session.selected_node_ids().is_empty());
    assert_eq!(said(&play, "snapshot_since refused"), 1);
}

#[test]
fn a_focus_change_asks_no_game_for_its_world_while_no_node_is_selected() {
    let mut play = shown([Game::default(), Game::default()]);

    play.session.focus_play_instance(1).unwrap();

    assert!(play.calls_to("snapshot_since").is_empty());
}

#[test]
fn a_composition_ends_in_the_game_that_loses_the_focus() {
    let ended = |index: usize| format!("{index} send_input Composition(Ended)");
    let mut play = Play::running([Game::default(), Game::default()]);
    let compose = |play: &mut Play, steps: &[PlayComposition]| {
        for step in steps {
            play.session.send_play_composition(step.clone()).unwrap();
        }
        play.calls();
    };
    let updated = PlayComposition::Updated {
        text: "ni".to_owned(),
        selection: None,
    };

    compose(&mut play, &[PlayComposition::Started]);
    play.session.focus_play_instance(1).unwrap();
    assert_eq!(play.calls_to("send_input"), [ended(0)]);

    compose(&mut play, &[PlayComposition::Started, updated]);
    play.session.focus_play_instance(0).unwrap();
    assert_eq!(play.calls_to("send_input"), [ended(1)], "each ends once");

    compose(&mut play, &[PlayComposition::Started, PlayComposition::Ended]);
    play.session.focus_play_instance(1).unwrap();
    assert!(play.calls_to("send_input").is_empty(), "one that ended is over");
}

#[test]
fn a_running_game_takes_the_focus_by_its_name() {
    let mut play = Play::with([Game::default(), Game::default(), Game::default()]);
    assert!(matches!(
        play.session.focus_play_game("client").unwrap_err(),
        SessionPlayError::NoActiveSession
    ));
    play.enter().unwrap();

    let focused = play.session.focus_play_game("server").unwrap();

    assert!(focused.is_success(), "{focused:?}");
    assert_eq!(play.session.focused_play_instance(), Some(1));

    play.end(2, End::Crashed).unwrap_err();
    for name in ["bot", "judge"] {
        let refusal = play.session.focus_play_game(name).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            format!("Play has no running game '{name}'; the games that run are: client, server")
        );
    }
    assert_eq!(play.session.focused_play_instance(), Some(1));
}
