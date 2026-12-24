use acacia_asset::RuntimeRole;
use acacia_editor::test_play_backend::{Backend, session};
use std::path::PathBuf;

use super::*;
use crate::test_support::arena_project::ArenaProject;

/// The refusal over an unbuilt native plugin or program, or over scripts that
/// were never compiled, is a variant that names its role, so that role's build
/// is made for that refusal alone: a backend refusal that merely reads like it
/// and every unrelated failure are reported instead.
///
/// The variants are produced by `acacia-editor-runtime` and reach here whole
/// -- in-process and over the play child's wire -- so nothing here replicates
/// a message.
#[test]
fn enter_play_refusals_route_to_their_own_recovery() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let native_plugins = Some(PendingPlayBuilds {
            native_plugins: role.into(),
            ..Default::default()
        });
        assert_eq!(missing_build(&unbuilt_plugin(role)), native_plugins);
        let unbuilt_program = PlayError::NativeScriptsNotBuilt {
            project_root: PathBuf::from("/game"),
            role,
            reason: "the image is missing".to_owned(),
        };
        assert_eq!(missing_build(&unbuilt_program), native_plugins);
        let scripts = Some(PendingPlayBuilds {
            scripts: role.into(),
            ..Default::default()
        });
        assert_eq!(missing_build(&unbuilt_scripts(role)), scripts);
    }

    // The same words, reported as an opaque backend failure: wording is not
    // what a build is keyed on, so these are reported, and nothing is built.
    for refusal in [
        unbuilt_plugin(RuntimeRole::Client),
        unbuilt_scripts(RuntimeRole::Client),
    ] {
        let phrased_like_it = PlayError::backend(refusal.to_string());
        assert_eq!(missing_build(&phrased_like_it), None);
    }

    let unrelated = PlayError::backend("load native plugin 'ghost' from /game/plugins/ghost: invalid ABI version 3");
    assert_eq!(missing_build(&unrelated), None);
    assert_eq!(missing_build(&PlayError::NotActive), None);
    assert_eq!(missing_build(&PlayError::AlreadyActive), None);
}

fn unbuilt_plugin(role: RuntimeRole) -> PlayError {
    PlayError::NativePluginNotBuilt {
        plugin: "ghost".to_owned(),
        role,
        dylib: PathBuf::from("/game/plugins/ghost/target/debug/libghost.dylib"),
        crate_dir: PathBuf::from("/game/plugins/ghost"),
    }
}

fn unbuilt_scripts(role: RuntimeRole) -> PlayError {
    PlayError::ScriptsNotBuilt {
        role,
        scripts_dir: PathBuf::from("/game/builds/editor/debug/scripts-native"),
    }
}

/// A failed enter reports the backend's error and the cleanup that failed
/// behind it as two things, not one string: the recovery decision reads the
/// error even when the cleanup added a sentence to what the user sees.
#[test]
fn a_failed_enter_keeps_its_play_error_beside_the_cleanup_text() {
    let failure = PlayActionError {
        error: unbuilt_plugin(RuntimeRole::Client),
        cleanup: Some("Exit play failed: no play backend is installed.".to_owned()),
    };

    assert!(missing_build(failure.play_error()).is_some_and(|builds| builds.native_plugins.client));

    let shown = failure.to_string();
    assert!(
        shown.starts_with("native plugin 'ghost'"),
        "the refusal must lead what the user is shown: {shown}"
    );
    assert!(
        shown.ends_with("; enter-play cleanup failed: Exit play failed: no play backend is installed."),
        "a failed cleanup must still be reported after it: {shown}"
    );
}

fn viewport() -> PlayViewport {
    crate::initialize_editor_registry();
    PlayViewport {
        width: 64,
        height: 64,
        ..PlayViewport::default()
    }
}

#[test]
fn renderer_seed_failure_cleans_up_the_running_backend() {
    let mut session = session(Backend::default());
    let error = enter_play(&mut session, viewport(), None, |_| {
        Err(crate::render_coordinator::RenderCoordinatorError::WorldView(
            crate::world_view::WorldViewError::renderer(std::io::Error::other("seed failed")),
        ))
    })
    .unwrap_err();
    assert!(
        matches!(error.play_error(), PlayError::Backend(message) if message == "seed failed"),
        "{error}"
    );
    assert!(!session.play_backend_active());
    assert!(session.play_session_state().can_enter());
}

#[test]
fn failed_entry_callback_cleans_up_before_any_renderer_seed() {
    let mut session = session(Backend {
        fail_enter: true,
        ..Default::default()
    });
    let error = enter_play(&mut session, viewport(), None, |_| {
        panic!("failed entry cannot seed a renderer")
    })
    .unwrap_err();
    assert!(
        matches!(error.play_error(), PlayError::Backend(message) if message.contains("entry callback failed")),
        "{error}"
    );
    assert!(!session.play_backend_active());
}

#[test]
fn restore_failure_keeps_the_backend_stopped_and_clears_scrub() {
    let mut session = session(Backend::default());
    enter_play(&mut session, viewport(), None, |_| Ok(())).unwrap();
    let scrub = std::cell::Cell::new(true);
    let error = exit_play(
        &mut session,
        || scrub.set(false),
        |_| {
            Err(crate::render_coordinator::RenderCoordinatorError::WorldView(
                crate::world_view::WorldViewError::renderer(std::io::Error::other("restore failed")),
            ))
        },
    )
    .unwrap_err();
    assert!(
        matches!(
            &error,
            ExitPlayError::RestoreWorld(crate::render_coordinator::RenderCoordinatorError::WorldView(
                crate::world_view::WorldViewError::Renderer(source)
            )) if source
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.to_string() == "restore failed")
        ),
        "{error}"
    );
    assert!(!scrub.get());
    assert!(!session.play_backend_active());
    assert!(session.play_session_state().can_enter());
}

#[test]
fn locked_reload_stays_pending_and_unlock_allows_reload() {
    use acacia_editor::session::ScriptReloadState;
    let mut session = session(Backend::default());
    enter_play(&mut session, viewport(), None, |_| Ok(())).unwrap();
    session.lock_script_reload();
    assert!(crate::script_build::reload_play_scripts(&mut session).is_err());
    assert_eq!(session.script_reload_state(), ScriptReloadState::ReloadPending);
    session.unlock_script_reload();
    assert!(crate::script_build::reload_play_scripts(&mut session).is_ok());
    assert_eq!(session.script_reload_state(), ScriptReloadState::Idle);
    assert!(session.play_backend_active());
    exit_play(&mut session, || {}, |_| Ok(())).unwrap();
}

/// The games of a plan can all name worlds of their own, so Play needs no open
/// one: the scene view is empty before the running world and after it.
#[test]
fn play_starts_and_ends_with_no_world_open() {
    let ArenaProject {
        folder: _folder,
        arena,
        mut session,
    } = ArenaProject::playing_through(Backend::default());
    let shown = std::cell::RefCell::new(Vec::new());
    let show = |world: &NodeFile| {
        shown.borrow_mut().push(world.header.name.clone());
        Ok(())
    };

    let refused = enter_play(&mut session, viewport(), None, show).unwrap_err();
    assert_eq!(refused.to_string(), "No world document is loaded to play.");
    assert!(shown.borrow().is_empty(), "the refused plan reached the scene view");

    enter_play(&mut session, viewport(), Some("arena"), show).unwrap();
    assert_eq!(session.play_snapshot().unwrap().nodes, arena.nodes);
    exit_play(&mut session, || {}, show).unwrap();

    assert_eq!(*shown.borrow(), ["Empty Viewport Preview", "Empty Viewport Preview"]);
    assert!(session.play_session_state().can_enter());
}

#[test]
fn the_scene_view_is_seeded_with_the_open_world_whatever_the_games_run() {
    let mut project = ArenaProject::playing_through(Backend::default());
    project.session.new_world(Some("assets/worlds/open.acacia".to_owned()));
    let open = project.session.to_node_file().unwrap();
    let mut seeded = None;

    enter_play(&mut project.session, viewport(), Some("arena"), |world| {
        seeded = Some(world.clone());
        Ok(())
    })
    .unwrap();

    assert_eq!(seeded, Some(open));
}
