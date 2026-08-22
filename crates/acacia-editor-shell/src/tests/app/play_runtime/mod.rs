use super::*;

/// The one enter-play refusal the shell recovers from must be recognised by
/// its real wording, and no other refusal may claim it. A refusal over missing
/// compiled scripts is reported to the user instead: building scripts is the
/// C# package's own action and is never started behind them.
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
    assert!(!play_error_requires_native_plugin_build(&unbuilt_scripts));

    let unrelated = "load native plugin 'ghost' from /game/plugins/ghost: \
             invalid ABI version 3";
    assert!(!play_error_requires_native_plugin_build(unrelated));
}
