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
