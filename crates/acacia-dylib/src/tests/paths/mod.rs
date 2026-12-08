use std::path::{Path, PathBuf};

use super::script_manifest_output_path;

/// The document's location is one rule with three parts: the plugin's own target
/// directory, a directory per target triple and profile, and a fixed file name.
/// The build writes by it and the editor reads by it, so a drift here silently
/// hides a project's scripts from the inspector.
#[test]
fn script_manifest_lands_under_the_plugin_target_directory() {
    assert_eq!(
        script_manifest_output_path(
            Path::new("/project/assets/scripts/rust"),
            "x86_64-unknown-linux-gnu",
            "debug",
        ),
        PathBuf::from(
            "/project/assets/scripts/rust/target/acacia-script-inspect/x86_64-unknown-linux-gnu/debug/scripts.json"
        )
    );
}

/// The profile is the artifact layout directory the caller already resolved, not
/// a cargo profile name to be mapped: `dylib_output_path` folds every unknown
/// profile onto `debug`, and this path deliberately does not.
#[test]
fn script_manifest_takes_the_profile_directory_verbatim() {
    assert_eq!(
        script_manifest_output_path(Path::new("plugin"), "aarch64-apple-darwin", "release"),
        PathBuf::from("plugin/target/acacia-script-inspect/aarch64-apple-darwin/release/scripts.json")
    );
}

#[test]
fn is_engine_import_name_matches_only_engine_owned_imports() {
    for owned in ["acacia_ffi", "acacia_net", "acacia_http_server"] {
        assert!(crate::is_engine_import_name(owned), "{owned}");
    }
    for non_owned in ["", "acacia_core", "custom_plugin", "acacia_ffi_extra"] {
        assert!(!crate::is_engine_import_name(non_owned), "{non_owned}");
    }
}
