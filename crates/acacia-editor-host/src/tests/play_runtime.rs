use acacia_editor::test_play_backend::{Backend, session};
use std::path::PathBuf;

use super::*;

/// The refusal over an unbuilt native plugin is a variant, so the recovery is
/// offered for that refusal and nothing else: a backend refusal that merely
/// reads like it, the compiled-scripts refusal (building scripts is the C#
/// package's own action and is never started behind the user), and every
/// unrelated failure are reported instead.
///
/// The variant is produced by `acacia-editor-runtime/src/native_play.rs`
/// and reaches here whole -- in-process and over the play child's wire -- so
/// nothing here replicates a message.
#[test]
fn enter_play_refusals_route_to_their_own_recovery() {
    let unbuilt_plugin = PlayError::NativePluginNotBuilt {
        plugin: "ghost".to_owned(),
        dylib: PathBuf::from("/game/plugins/ghost/target/debug/libghost.dylib"),
        crate_dir: PathBuf::from("/game/plugins/ghost"),
    };
    assert!(play_error_requires_native_plugin_build(&unbuilt_plugin));

    // The same words, reported as an opaque backend failure: wording is not
    // what the offer is keyed on, so this one is reported, not rebuilt.
    let phrased_like_it = PlayError::backend(unbuilt_plugin.to_string());
    assert!(!play_error_requires_native_plugin_build(&phrased_like_it));

    let unbuilt_scripts = PlayError::backend(format!(
        "world contains authored scripts but compiled scripts are not available at {}; run Build Scripts before entering play",
        "/game/builds/editor/debug/scripts"
    ));
    assert!(!play_error_requires_native_plugin_build(&unbuilt_scripts));

    let unrelated = PlayError::backend("load native plugin 'ghost' from /game/plugins/ghost: invalid ABI version 3");
    assert!(!play_error_requires_native_plugin_build(&unrelated));
    assert!(!play_error_requires_native_plugin_build(&PlayError::NotActive));
    assert!(!play_error_requires_native_plugin_build(&PlayError::AlreadyActive));
}

/// A failed enter reports the backend's error and the cleanup that failed
/// behind it as two things, not one string: the recovery decision reads the
/// error even when the cleanup added a sentence to what the user sees.
#[test]
fn a_failed_enter_keeps_its_play_error_beside_the_cleanup_text() {
    let failure = PlayActionError {
        error: PlayError::NativePluginNotBuilt {
            plugin: "ghost".to_owned(),
            dylib: PathBuf::from("/game/plugins/ghost/target/debug/libghost.dylib"),
            crate_dir: PathBuf::from("/game/plugins/ghost"),
        },
        cleanup: Some("Exit play failed: no play backend is installed.".to_owned()),
    };

    assert!(play_error_requires_native_plugin_build(failure.play_error()));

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
    let error = enter_play(&mut session, viewport(), |_| {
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
    let error = enter_play(&mut session, viewport(), |_| {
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
    enter_play(&mut session, viewport(), |_| Ok(())).unwrap();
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
    enter_play(&mut session, viewport(), |_| Ok(())).unwrap();
    session.lock_script_reload();
    assert!(crate::script_build::reload_play_scripts(&mut session).is_err());
    assert_eq!(session.script_reload_state(), ScriptReloadState::ReloadPending);
    session.unlock_script_reload();
    assert!(crate::script_build::reload_play_scripts(&mut session).is_ok());
    assert_eq!(session.script_reload_state(), ScriptReloadState::Idle);
    assert!(session.play_backend_active());
    exit_play(&mut session, || {}, |_| Ok(())).unwrap();
}
