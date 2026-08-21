use super::*;

/// The refusal an unbuilt native plugin produces is a cross-crate contract:
/// the editor shell recognizes it by the phrase pinned here and offers to
/// build the plugin instead of showing a dead end. The matching side is
/// `acacia-editor-shell/src/app/play_runtime.rs`; changing this wording
/// without changing that one silently disables the recovery.
#[test]
fn unbuilt_plugin_refusal_carries_the_phrase_the_shell_matches() {
    let plugin = ResolvedNativePlugin {
        key: "ghost".to_owned(),
        package_name: "ghost".to_owned(),
        library_name: "ghost".to_owned(),
        crate_dir: PathBuf::from("/nonexistent/plugins/ghost"),
        cargo_manifest: toml::Value::Table(toml::Table::new()),
    };

    let error = load_and_wire(&mut App::new(), std::slice::from_ref(&plugin))
        .expect_err("a plugin with no compiled dylib must be refused");

    assert!(
        error.contains("has no compiled dylib at"),
        "the shell keys its rebuild offer on this phrase: {error}"
    );
    assert!(
        error.contains("native plugin 'ghost'"),
        "the refusal must name the plugin package: {error}"
    );
    assert!(
        error.contains(&dylib_path(&plugin).display().to_string()),
        "the refusal must name the path that was missing: {error}"
    );
}
