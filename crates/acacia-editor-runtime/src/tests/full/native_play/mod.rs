use super::*;

/// The refusal an unbuilt native plugin produces is a cross-crate contract: the
/// editor shell answers it by offering to build the plugin instead of showing a
/// dead end, and it recognizes it as `PlayError::NativePluginNotBuilt`. What is
/// pinned here is the variant and the three things it must carry, because the
/// matching side (`acacia-editor-app/src/app/play_runtime.rs`) reads the
/// variant and the console reads the fields. No wording is involved on either
/// side, so rephrasing the message can no longer disable the recovery.
#[test]
fn an_unbuilt_plugin_is_refused_by_variant_naming_the_plugin_dylib_and_crate() {
    let plugin = ResolvedNativePlugin {
        carries_rust_scripts: false,
        features: Default::default(),
        key: "ghost".to_owned(),
        package_name: "ghost".to_owned(),
        library_name: "ghost".to_owned(),
        crate_dir: PathBuf::from("/nonexistent/plugins/ghost"),
        workspace_root: PathBuf::from("/nonexistent/plugins/ghost"),
        cargo_manifest: toml::Value::Table(toml::Table::new()),
    };

    let error = load_and_wire(&mut App::new(), std::slice::from_ref(&plugin))
        .expect_err("a plugin with no compiled dylib must be refused");

    match error {
        PlayError::NativePluginNotBuilt {
            plugin: refused,
            dylib,
            crate_dir,
        } => {
            assert_eq!(
                refused, plugin.package_name,
                "the refusal must name the plugin package"
            );
            assert_eq!(
                dylib,
                dylib_path(&plugin),
                "the refusal must name the path that was missing"
            );
            assert_eq!(
                crate_dir, plugin.crate_dir,
                "the refusal must name the crate that builds it"
            );
        }
        other => panic!("an unbuilt plugin must be refused as NativePluginNotBuilt, got {other:?}"),
    }
}
