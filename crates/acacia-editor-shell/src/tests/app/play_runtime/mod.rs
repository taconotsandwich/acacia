
use super::*;

/// The two enter-play refusals the shell can recover from must be told apart
/// by their real wording, and each must route to exactly one recovery.
///
/// The native message is produced by
/// `acacia-editor-runtime/src/full/native_play.rs`, which pins the same
/// phrase from its own side; this replica is built with that format string so
/// a reworded refusal shows up here rather than as a silently dead offer.
#[test]
fn enter_play_refusals_route_to_their_own_recovery() {
    let unbuilt_plugin = format!(
            "native plugin '{name}' has no compiled dylib at {dylib}; build it with `cargo build` in {crate_dir} before entering play",
            name = "ghost",
            dylib = "/game/plugins/ghost/target/debug/libghost.dylib",
            crate_dir = "/game/plugins/ghost",
        );
    let unbuilt_scripts = format!(
            "world contains authored scripts but compiled scripts are not available at {}; run Build Scripts before entering play",
            "/game/build/editor/debug/scripts"
        );

    assert!(play_error_requires_native_plugin_build(&unbuilt_plugin));
    assert!(!play_error_requires_script_build(&unbuilt_plugin));

    assert!(play_error_requires_script_build(&unbuilt_scripts));
    assert!(!play_error_requires_native_plugin_build(&unbuilt_scripts));

    let unrelated = "load native plugin 'ghost' from /game/plugins/ghost: \
             invalid ABI version 3";
    assert!(!play_error_requires_native_plugin_build(unrelated));
    assert!(!play_error_requires_script_build(unrelated));
}
