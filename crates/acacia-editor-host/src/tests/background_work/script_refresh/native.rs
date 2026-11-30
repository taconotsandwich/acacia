use super::*;
use acacia_editor::session::ScriptChangePolicy;
use std::sync::atomic::Ordering;

fn playing(policy: ScriptChangePolicy, managed: bool) -> (Fixture, Arc<std::sync::atomic::AtomicUsize>) {
    let f = Fixture::with_native(true);
    let backend = Backend {
        without_managed_scripts: !managed,
        ..Default::default()
    };
    let reloads = backend.reloads.clone();
    f.session.borrow_mut().install_play_backend(backend).unwrap();
    f.session.borrow_mut().set_script_change_policy(policy);
    f.session.borrow_mut().enter_play_mode().unwrap();
    (f, reloads)
}

#[test]
fn rust_save_builds_but_defers_running_code_with_one_console_message() {
    for managed in [true, false] {
        let (mut f, reloads) = playing(ScriptChangePolicy::ReloadAndContinue, managed);
        let before = f.session.borrow().play_snapshot().unwrap();
        f.save("gameplay/src/lib.rs");
        f.tick(QUIET);
        f.tick(QUIET);
        assert_eq!(f.builds(), 1);
        f.finish();
        assert_eq!(*f.builder.requests.lock().unwrap(), [true]);
        assert_eq!(reloads.load(Ordering::SeqCst), 0);
        assert!(f.session.borrow().play_backend_active());
        assert_eq!(f.session.borrow().play_snapshot().unwrap(), before);
        assert_eq!(
            f.session.borrow().script_reload_state(),
            ScriptReloadState::ReloadPending
        );
        f.tick(QUIET * 2);
        let messages = f
            .session
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| {
                entry.message
                    == "Rust scripts cannot reload while Play is running; rebuilt scripts will apply when Play stops."
            })
            .count();
        assert_eq!(messages, 1);
        f.play.exit().unwrap();
        assert!(!f.session.borrow().play_backend_active());
        f.session.borrow_mut().enter_play_mode().unwrap();
        assert!(f.session.borrow().play_backend_active());
        assert_eq!(reloads.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn rust_saves_keep_the_explicit_reload_policies() {
    for policy in [
        ScriptChangePolicy::ReloadAfterPlay,
        ScriptChangePolicy::StopPlayAndReload,
    ] {
        let (mut f, reloads) = playing(policy, true);
        f.save("gameplay/src/lib.rs");
        f.tick(QUIET);
        f.tick(QUIET);
        assert_eq!(f.builds(), 1);
        f.finish();
        assert_eq!(reloads.load(Ordering::SeqCst), 0);
        assert_eq!(
            f.session.borrow().play_backend_active(),
            policy == ScriptChangePolicy::ReloadAfterPlay
        );
        assert_eq!(
            f.session.borrow().script_reload_state(),
            if policy == ScriptChangePolicy::ReloadAfterPlay {
                ScriptReloadState::ReloadPending
            } else {
                ScriptReloadState::Idle
            }
        );
    }
}

#[test]
fn rust_crate_manifests_trigger_builds_but_unrelated_rust_files_do_not() {
    for source in ["gameplay/src/lib.rs", "gameplay/Cargo.toml", "gameplay/Cargo.lock"] {
        let mut f = Fixture::with_native(true);
        f.save(source);
        f.tick(QUIET);
        f.tick(QUIET);
        assert_eq!(f.builds(), 1, "{source}");
        f.finish();
    }
    let mut f = Fixture::with_native(true);
    for source in [
        "other/src/lib.rs",
        "other/Cargo.toml",
        "gameplay/target/debug/build/generated.rs",
        "gameplay/readme.txt",
    ] {
        f.save(source);
        f.tick(QUIET * 2);
        f.tick(QUIET * 2);
    }
    assert_eq!(f.builds(), 0);
}

#[test]
fn failed_rust_build_keeps_the_running_code() {
    let (mut f, reloads) = playing(ScriptChangePolicy::ReloadAndContinue, true);
    *f.builder.failure.lock().unwrap() = Some(EditorProjectError::RustScriptBuildFailed(
        "native fixture compile error".into(),
    ));
    let before = f.session.borrow().play_snapshot().unwrap();
    f.save("gameplay/src/lib.rs");
    f.tick(QUIET);
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert_eq!(reloads.load(Ordering::SeqCst), 0);
    assert_eq!(f.session.borrow().play_snapshot().unwrap(), before);
    assert!(f.session.borrow().play_backend_active());
    assert_eq!(
        f.session.borrow().script_reload_state(),
        ScriptReloadState::ReloadFailed
    );
}

#[test]
fn opening_a_project_whose_editor_plugins_never_built_builds_them_once() {
    let mut f = Fixture::with_editor_plugin();
    f.tick(QUIET);
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert_eq!(*f.builder.requests.lock().unwrap(), [true]);
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 1);
}
