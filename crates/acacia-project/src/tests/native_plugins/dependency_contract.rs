use super::*;

/// How the linker names the directory of the image being loaded.
#[cfg(target_os = "macos")]
const LOADER_DIR: &str = "@loader_path";
#[cfg(not(target_os = "macos"))]
const LOADER_DIR: &str = "$ORIGIN";

#[test]
fn importer_with_private_search_path_is_rejected_before_publication() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-importer");
    std::fs::write(
        project.path().join("plugins/sample/build.rs"),
        format!("fn main() {{ println!(\"cargo:rustc-link-arg=-Wl,-rpath,{LOADER_DIR}\"); }}\n"),
    )
    .unwrap();
    let manifest = importer_manifest("sample = { path = 'plugins/sample', importers = true }");
    let error = prepare_host_importer_artifacts(project.path(), &manifest, HostPluginRole::Client, None, &|| false)
        .unwrap_err();
    assert!(
        matches!(
            &error,
            NativePluginError::UnsupportedImporterDependencies {
                plugin,
                source: acacia_dylib::importer_dependencies::ImporterDependencyError::UnsupportedSearchPath {
                    search_path,
                    ..
                },
            } if plugin == "sample" && search_path == LOADER_DIR
        ),
        "{error}"
    );
    assert!(
        !acacia_paths::project_cache_dir(project.path())
            .join("native-host/sample/artifacts")
            .exists()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn only_an_editor_plugin_may_link_a_system_framework() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-plugin");
    std::fs::write(
        project.path().join("plugins/sample/src/lib.rs"),
        "#[link(name = \"CoreFoundation\", kind = \"framework\")]\nextern \"C\" {\n    fn CFAbsoluteTimeGetCurrent() -> f64;\n}\n\n#[unsafe(no_mangle)]\npub extern \"C\" fn sample_now() -> f64 {\n    unsafe { CFAbsoluteTimeGetCurrent() }\n}\n",
    )
    .unwrap();
    let manifest = importer_manifest("sample = { path = 'plugins/sample', importers = true, editor = true }");

    editor_native::build(project.path(), &manifest, &|| false).unwrap();
    let error = prepare_host_importer_artifacts(project.path(), &manifest, HostPluginRole::Client, None, &|| false)
        .unwrap_err();
    assert!(
        matches!(
            &error,
            NativePluginError::UnsupportedImporterDependencies {
                plugin,
                source: acacia_dylib::importer_dependencies::ImporterDependencyError::UnsupportedDependency {
                    dependency,
                    ..
                },
            } if plugin == "sample" && dependency.contains("CoreFoundation.framework")
        ),
        "{error}"
    );
}
