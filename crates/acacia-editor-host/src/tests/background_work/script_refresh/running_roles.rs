//! What a script build covers while the games of a plan run, and when they
//! reload their scripts.

use super::play_roles::{choose, planned, with_plans};
use super::*;
use crate::script_build::{ScriptReloadError, reload_play_scripts};
use crate::test_support::games::Games;
use crate::test_support::script_builds::ScriptBuilds;
use acacia_asset::RuntimeRole::{Client, Server};
use acacia_editor::session::ScriptChangePolicy;
use std::sync::atomic::Ordering;

const RUST_SOURCE: &str = "gameplay/src/lib.rs";

/// The project of `f`, played by [`Games`] and built by [`ScriptBuilds`].
fn project(f: Fixture) -> (Fixture, Games, Arc<ScriptBuilds>) {
    let games = Games::default();
    f.session.borrow_mut().install_play_backend(games.clone()).unwrap();
    let builds = ScriptBuilds::of(&f.background);
    (f, games, builds)
}

fn managed() -> (Fixture, Games, Arc<ScriptBuilds>) {
    project(planned(""))
}

fn native() -> (Fixture, Games, Arc<ScriptBuilds>) {
    project(with_plans(Fixture::with_native(true), ""))
}

fn play(f: &Fixture, plan: &str) {
    choose(f, plan);
    f.session.borrow_mut().enter_play_mode().unwrap();
}

/// Have the editor build `source` by itself, after an edit.
fn edit(f: &mut Fixture, source: &str) {
    f.save(source);
    f.tick(QUIET);
    f.tick(QUIET);
}

fn save(f: &mut Fixture) {
    edit(f, "assets/scripts/csharp/Game.cs");
}

fn build_route(f: &mut Fixture) {
    let outcome = crate::live_routes::build_scripts(&mut f.session.borrow_mut(), &f.background);
    assert!(outcome.response.is_success(), "{}", outcome.response.message);
}

fn reloads(games: &Games) -> usize {
    games.reloads.load(Ordering::SeqCst)
}

fn reload_state(f: &Fixture) -> ScriptReloadState {
    f.session.borrow().script_reload_state()
}

fn statuses(f: &Fixture) -> Vec<EditorJobStatus> {
    f.session.borrow().jobs().into_iter().map(|job| job.status).collect()
}

#[test]
fn a_script_build_covers_the_roles_of_the_running_games() {
    for start in [save as fn(&mut Fixture), build_route] {
        for (plan, halves, running) in [
            (None, &[(Client, false)][..], 0),
            (Some("Client"), &[(Client, false)], 1),
            (Some("served"), &[(Client, false), (Server, false)], 2),
            (Some("servers"), &[(Client, false), (Server, false)], 2),
        ] {
            let (mut f, games, builds) = managed();
            if let Some(plan) = plan {
                play(&f, plan);
            }
            start(&mut f);
            assert_eq!(builds.take(&f.background), halves, "{plan:?}");
            assert_eq!(reloads(&games), 0, "a game waits for the whole build");
            f.finish();
            assert_eq!(reloads(&games), running, "{plan:?}");
            assert_eq!(reload_state(&f), ScriptReloadState::Idle);
            f.tick(QUIET * 4);
            assert_eq!(statuses(&f), [EditorJobStatus::Succeeded], "{plan:?}");
        }
    }
}

#[test]
fn an_edit_of_rust_scripts_builds_the_program_of_each_running_role() {
    let (mut f, games, builds) = native();
    play(&f, "served");
    edit(&mut f, RUST_SOURCE);
    f.finish();
    assert_eq!(builds.take(&f.background), [(Client, true), (Server, true)]);
    assert_eq!(statuses(&f), [EditorJobStatus::Succeeded]);
    assert_eq!(reloads(&games), 0);
    assert_eq!(reload_state(&f), ScriptReloadState::ReloadPending);
}

#[test]
fn a_failed_server_half_leaves_the_running_games_the_clients() {
    let (mut f, games, builds) = managed();
    play(&f, "served");
    builds.fail(Some(Server));
    save(&mut f);
    f.finish();
    assert_eq!(builds.take(&f.background), [(Client, false), (Server, false)]);
    assert_eq!(statuses(&f), [EditorJobStatus::Failed]);
    let errors = super::play_wait::errors(&f);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("the server build failed"), "{errors:?}");
    assert!(f.session.borrow().play_backend_active());
    assert_eq!(reloads(&games), 2, "the server loads its last build again");
    assert_eq!(reload_state(&f), ScriptReloadState::Idle);
    f.tick(QUIET * 4);
    assert_eq!(f.builds(), 1, "a failed half is not built again by itself");

    builds.fail(None);
    save(&mut f);
    f.finish();
    assert_eq!(builds.take(&f.background), [(Client, false), (Server, false)]);
    assert_eq!(reloads(&games), 4);
}

#[test]
fn a_failed_server_half_keeps_an_edit_of_rust_scripts_due() {
    let (mut f, _, builds) = native();
    play(&f, "served");
    builds.fail(Some(Server));
    edit(&mut f, RUST_SOURCE);
    f.finish();
    assert_eq!(statuses(&f), [EditorJobStatus::Failed]);
    builds.fail(None);
    builds.take(&f.background);
    save(&mut f);
    f.finish();
    assert_eq!(builds.take(&f.background), [(Client, true), (Server, true)]);
}

#[test]
fn a_failed_client_half_reloads_no_game() {
    let (mut f, games, builds) = managed();
    play(&f, "served");
    builds.fail(Some(Client));
    save(&mut f);
    f.finish();
    assert_eq!(builds.take(&f.background), [(Client, false)]);
    assert_eq!(statuses(&f), [EditorJobStatus::Failed]);
    assert!(f.session.borrow().play_backend_active());
    assert_eq!(reloads(&games), 0);
    assert_eq!(reload_state(&f), ScriptReloadState::ReloadFailed);
}

#[test]
fn games_wait_for_the_server_half_a_build_from_before_them_leaves_out() {
    for auto_refresh in [true, false] {
        let (mut f, games, builds) = managed();
        super::preferences::user_preferences(&f, auto_refresh);
        build_route(&mut f);
        play(&f, "served");
        f.finish();
        assert_eq!(reloads(&games), 0);
        assert_eq!(reload_state(&f), ScriptReloadState::Building);
        assert_eq!(
            builds.take(&f.background),
            [(Client, false), (Client, false), (Server, false)]
        );
        let first = f.session.borrow().jobs()[0].message.clone();
        assert!(first.contains("The games reload once"), "{first}");
        f.finish();
        assert_eq!(reloads(&games), 2);
        assert_eq!(reload_state(&f), ScriptReloadState::Idle);
        f.tick(QUIET * 4);
        assert_eq!(
            statuses(&f),
            [EditorJobStatus::Succeeded, EditorJobStatus::Succeeded],
            "auto refresh {auto_refresh}"
        );
        assert!(super::play_wait::errors(&f).is_empty());
    }
}

#[test]
fn the_wait_for_the_servers_half_ends_however_that_build_does() {
    use EditorJobStatus::{Cancelled, Failed};
    for (failing, cancelled, status, reloaded, state) in [
        (Server, false, Failed, 2, ScriptReloadState::Idle),
        (Server, true, Cancelled, 2, ScriptReloadState::Idle),
        (Client, false, Failed, 0, ScriptReloadState::ReloadFailed),
        (Client, true, Cancelled, 0, ScriptReloadState::Idle),
    ] {
        let (mut f, games, builds) = managed();
        build_route(&mut f);
        play(&f, "served");
        assert_eq!(builds.take(&f.background), [(Client, false)]);
        builds.fail(Some(failing));
        f.finish();
        assert_eq!(reload_state(&f), ScriptReloadState::Building);
        if cancelled {
            let job = f.session.borrow().jobs()[1].id;
            f.background.cancel_job(&mut f.session.borrow_mut(), job);
        }
        f.finish();
        let case = format!("{failing:?} cancelled {cancelled}");
        assert_eq!(statuses(&f), [EditorJobStatus::Succeeded, status], "{case}");
        assert_eq!(reloads(&games), reloaded, "{case}");
        assert_eq!(reload_state(&f), state, "{case}");
        f.tick(QUIET * 4);
        assert_eq!(f.builds(), 2, "{case}");
        assert_eq!(reload_state(&f), state, "{case}");
    }
}

#[test]
fn a_play_that_still_waits_does_not_hold_back_the_servers_half() {
    let (mut f, games, builds) = managed();
    build_route(&mut f);
    choose(&f, "served");
    let pending = crate::play_builds::PendingPlayBuilds {
        scripts: BuildRoles::BOTH,
        ..Default::default()
    };
    let waits = f.play.build_then_play(&f.background, pending, None, None).unwrap();
    assert!(!waits.into_build().unwrap().worker_started);
    f.play.enter(None).unwrap();
    f.finish();
    assert_eq!(
        builds.take(&f.background),
        [(Client, false), (Client, false), (Server, false)]
    );
    f.finish();
    assert_eq!(reloads(&games), 2);
    assert_eq!(reload_state(&f), ScriptReloadState::Idle);
    assert!(super::play_wait::errors(&f).is_empty());
}

#[test]
fn rust_scripts_a_build_made_for_the_client_alone_are_built_for_the_server_too() {
    let (mut f, games, builds) = native();
    edit(&mut f, RUST_SOURCE);
    play(&f, "served");
    f.finish();
    assert_eq!(
        builds.take(&f.background),
        [(Client, true), (Client, true), (Server, true)]
    );
    f.finish();
    assert_eq!(reloads(&games), 0);
    assert_eq!(reload_state(&f), ScriptReloadState::ReloadPending);
    f.tick(QUIET * 4);
    assert_eq!(f.builds(), 2);
}

#[test]
fn the_other_policies_keep_their_word_when_a_build_leaves_the_server_out() {
    for (policy, built, playing, state) in [
        (
            ScriptChangePolicy::ReloadAfterPlay,
            2,
            true,
            ScriptReloadState::ReloadPending,
        ),
        (ScriptChangePolicy::StopPlayAndReload, 1, false, ScriptReloadState::Idle),
    ] {
        let (mut f, games, _) = managed();
        f.session.borrow_mut().set_script_change_policy(policy);
        build_route(&mut f);
        play(&f, "served");
        f.finish();
        assert_eq!(f.builds(), built, "{policy:?}");
        f.finish();
        assert_eq!(f.session.borrow().play_backend_active(), playing, "{policy:?}");
        assert_eq!(reload_state(&f), state, "{policy:?}");
        assert_eq!(reloads(&games), 0, "{policy:?}");
        assert_eq!(f.builds(), built, "{policy:?}");
    }
}

#[test]
fn a_server_that_ended_is_not_built() {
    let (mut f, games, builds) = managed();
    build_route(&mut f);
    play(&f, "served");
    games.crash.store(true, Ordering::SeqCst);
    f.session.borrow_mut().step_play_mode(1).unwrap_err();
    f.finish();
    assert_eq!(reloads(&games), 1, "the player reloads without the server");
    save(&mut f);
    f.finish();
    assert_eq!(builds.take(&f.background), [(Client, false), (Client, false)]);
    assert_eq!(reloads(&games), 2);
}

#[test]
fn a_reload_asked_for_during_a_build_is_refused() {
    let (mut f, games, _) = managed();
    play(&f, "served");
    build_route(&mut f);
    let refused = reload_play_scripts(&mut f.session.borrow_mut()).unwrap_err();
    assert!(matches!(refused, ScriptReloadError::Building), "{refused}");
    assert_eq!(reload_state(&f), ScriptReloadState::Building);
    assert_eq!(reloads(&games), 0);
    f.finish();
    assert_eq!(reloads(&games), 2);
}
