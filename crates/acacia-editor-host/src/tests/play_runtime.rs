use std::path::PathBuf;

use super::*;

/// The refusal over an unbuilt native plugin is a variant, so the recovery is
/// offered for that refusal and nothing else: a backend refusal that merely
/// reads like it, the compiled-scripts refusal (building scripts is the C#
/// package's own action and is never started behind the user), and every
/// unrelated failure are reported instead.
///
/// The variant is produced by `acacia-editor-runtime/src/full/native_play.rs`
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

    let unrelated = PlayError::backend(
        "load native plugin 'ghost' from /game/plugins/ghost: invalid ABI version 3",
    );
    assert!(!play_error_requires_native_plugin_build(&unrelated));
    assert!(!play_error_requires_native_plugin_build(
        &PlayError::NotActive
    ));
    assert!(!play_error_requires_native_plugin_build(
        &PlayError::AlreadyActive
    ));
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

    assert!(play_error_requires_native_plugin_build(
        failure.play_error()
    ));

    let shown = failure.to_string();
    assert!(
        shown.starts_with("native plugin 'ghost'"),
        "the refusal must lead what the user is shown: {shown}"
    );
    assert!(
        shown.ends_with(
            "; enter-play cleanup failed: Exit play failed: no play backend is installed."
        ),
        "a failed cleanup must still be reported after it: {shown}"
    );
}

#[derive(Debug, Default)]
struct Backend {
    world: Option<NodeFile>,
    fail_enter: bool,
}

impl acacia_editor::play::PlayModeBackend for Backend {
    fn set_viewport_size(&mut self, _width: u32, _height: u32) -> Result<(), PlayError> {
        Ok(())
    }
    fn enter(
        &mut self,
        world: &NodeFile,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::PlayStepResult, PlayError> {
        self.world = Some(world.clone());
        if self.fail_enter {
            return Err(PlayError::backend("entry callback failed"));
        }
        Ok(acacia_editor::play::PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }
    fn step(&mut self, frames: u32) -> Result<acacia_editor::play::PlayStepResult, PlayError> {
        Ok(acacia_editor::play::PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
        })
    }
    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        Ok(())
    }
    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }
    fn is_active(&self) -> bool {
        self.world.is_some()
    }
    fn scripts_loaded(&self) -> bool {
        true
    }
    fn reload_scripts(
        &mut self,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::ScriptReloadResult, PlayError> {
        Ok(acacia_editor::play::ScriptReloadResult {
            mode: acacia_editor::play::ScriptReloadMode::Patch,
            message: "Reloaded scripts".into(),
        })
    }
}

fn session(backend: Backend) -> EditorSession {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}

#[test]
fn renderer_seed_failure_cleans_up_the_running_backend() {
    let mut session = session(Backend::default());
    let error = enter_play(&mut session, (64, 64), |_| Err("seed failed".into())).unwrap_err();
    assert_eq!(error.to_string(), "seed failed");
    assert!(!session.play_backend_active());
    assert!(session.play_session_state().can_enter());
}

#[test]
fn failed_entry_callback_cleans_up_before_any_renderer_seed() {
    let mut session = session(Backend {
        fail_enter: true,
        ..Default::default()
    });
    let error = enter_play(&mut session, (64, 64), |_| {
        panic!("failed entry cannot seed a renderer")
    })
    .unwrap_err();
    assert!(error.to_string().contains("entry callback failed"));
    assert!(!session.play_backend_active());
}

#[test]
fn restore_failure_keeps_the_backend_stopped_and_clears_scrub() {
    let mut session = session(Backend::default());
    enter_play(&mut session, (64, 64), |_| Ok(())).unwrap();
    let scrub = std::cell::Cell::new(true);
    let error = exit_play(
        &mut session,
        || scrub.set(false),
        |_| Err("restore failed".into()),
    )
    .unwrap_err();
    assert_eq!(error, "restore failed");
    assert!(!scrub.get());
    assert!(!session.play_backend_active());
    assert!(session.play_session_state().can_enter());
}

#[test]
fn locked_reload_stays_pending_and_unlock_allows_reload() {
    use acacia_editor::session::ScriptReloadState;
    let mut session = session(Backend::default());
    enter_play(&mut session, (64, 64), |_| Ok(())).unwrap();
    session.lock_script_reload();
    assert!(crate::script_build::reload_play_scripts(&mut session).is_err());
    assert_eq!(
        session.script_reload_state(),
        ScriptReloadState::ReloadPending
    );
    session.unlock_script_reload();
    assert!(crate::script_build::reload_play_scripts(&mut session).is_ok());
    assert_eq!(session.script_reload_state(), ScriptReloadState::Idle);
    assert!(session.play_backend_active());
    exit_play(&mut session, || {}, |_| Ok(())).unwrap();
}
