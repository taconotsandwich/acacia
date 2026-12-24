use super::*;
use crate::test_support::games::Games;
use acacia_editor::package::PresetCounts;
use std::sync::atomic::Ordering;

const NONE: BuildRoles = BuildRoles {
    client: false,
    server: false,
};
const CLIENT: BuildRoles = BuildRoles::CLIENT;
const SERVER: BuildRoles = BuildRoles::SERVER;
const BOTH: BuildRoles = BuildRoles::BOTH;

#[test]
fn a_client_is_built_before_a_server() {
    let order = |roles: BuildRoles| roles.iter().collect::<Vec<_>>();
    assert_eq!(order(NONE), []);
    assert_eq!(order(CLIENT), [RuntimeRole::Client]);
    assert_eq!(order(SERVER), [RuntimeRole::Server]);
    assert_eq!(order(BOTH), [RuntimeRole::Client, RuntimeRole::Server]);
    assert_eq!(
        [NONE, CLIENT, SERVER, BOTH].map(BuildRoles::any),
        [false, true, true, true]
    );
}

#[test]
fn a_role_set_holds_the_roles_it_is_made_of() {
    let of = |roles: &[RuntimeRole]| roles.iter().copied().collect::<BuildRoles>();
    assert_eq!(of(&[]), NONE);
    assert_eq!(of(&[RuntimeRole::Client, RuntimeRole::Client]), CLIENT);
    assert_eq!(of(&[RuntimeRole::Server]), SERVER);
    assert_eq!(of(&[RuntimeRole::Server, RuntimeRole::Client]), BOTH);
}

#[test]
fn role_sets_join_and_part_by_role() {
    for (left, right, joined, parted, covered) in [
        (NONE, NONE, NONE, NONE, true),
        (NONE, CLIENT, CLIENT, NONE, false),
        (CLIENT, NONE, CLIENT, CLIENT, true),
        (CLIENT, CLIENT, CLIENT, NONE, true),
        (CLIENT, SERVER, BOTH, CLIENT, false),
        (CLIENT, BOTH, BOTH, NONE, false),
        (SERVER, CLIENT, BOTH, SERVER, false),
        (SERVER, SERVER, SERVER, NONE, true),
        (SERVER, BOTH, BOTH, NONE, false),
        (BOTH, CLIENT, BOTH, SERVER, true),
        (BOTH, SERVER, BOTH, CLIENT, true),
        (BOTH, BOTH, BOTH, NONE, true),
    ] {
        assert_eq!(left.with(right), joined, "{left:?} with {right:?}");
        assert_eq!(left.without(right), parted, "{left:?} without {right:?}");
        assert_eq!(left.covers(right), covered, "{left:?} covers {right:?}");
    }
}

const PLANS: &str = r#"
[[plans.served.instance]]
name = "server"
role = "server"
[[plans.served.instance]]
name = "player"
[[plans.servers.instance]]
name = "server"
role = "server"
[[plans.invited.instance]]
name = "player"
[[plans.invited.instance]]
name = "server"
role = "server"
launch = { "net.invite" = "{player:net.address}" }
"#;

/// A session that can play the project with [`PLANS`] in its manifest.
fn session(games: Games) -> (tempfile::TempDir, EditorSession) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        format!("[project]\nname = \"roles\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n{PLANS}"),
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Roles", project.path().display().to_string(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(games).unwrap();
    (project, session)
}

#[test]
fn the_scripts_in_use_are_the_editors_and_those_of_the_running_games() {
    let (_project, mut session) = session(Games::default());
    for (plan, in_use) in [
        ("Client", CLIENT),
        ("served", BOTH),
        ("servers", BOTH),
        ("invited", BOTH),
    ] {
        session.choose_play_plan(plan, PresetCounts::default()).unwrap();
        assert_eq!(BuildRoles::in_use(&session), CLIENT, "Play runs nothing yet");
        session.enter_play_mode().unwrap();
        assert_eq!(BuildRoles::in_use(&session), in_use, "{plan}");
        session.exit_play_mode().unwrap();
        assert_eq!(BuildRoles::in_use(&session), CLIENT, "Play has ended");
    }
}

#[test]
fn the_scripts_of_a_server_that_ended_are_not_in_use() {
    let games = Games::default();
    let (_project, mut session) = session(games.clone());
    session.choose_play_plan("served", PresetCounts::default()).unwrap();
    session.enter_play_mode().unwrap();
    games.crash.store(true, Ordering::SeqCst);
    session.step_play_mode(1).unwrap_err();
    assert!(session.play_session_state().is_active(), "the player plays on");
    assert_eq!(BuildRoles::in_use(&session), CLIENT);
    session.exit_play_mode().unwrap();
}
