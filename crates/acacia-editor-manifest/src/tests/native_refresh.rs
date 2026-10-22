use super::*;

#[test]
fn an_unbuilt_project_preserves_metadata_without_resolving_plugin_sources() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[engine.packages]\n[native_plugins]\ngame = { path = \"not-present-yet\", importers = false }\n",
    )
    .unwrap();
    let scripts = project.path().join(SCRIPTS_DIR);
    std::fs::create_dir_all(&scripts).unwrap();
    for name in [native_manifest::FILE_NAME, native_manifest::DATA_FILE_NAME] {
        std::fs::write(scripts.join(name), "previous metadata").unwrap();
    }
    assert_eq!(
        refresh_native_script_manifest(project.path()).unwrap(),
        NativeScriptManifestRefresh::NotBuilt {
            plugin: "game".into()
        }
    );
    for name in [native_manifest::FILE_NAME, native_manifest::DATA_FILE_NAME] {
        assert_eq!(
            std::fs::read_to_string(scripts.join(name)).unwrap(),
            "previous metadata"
        );
    }
    std::fs::write(project.path().join("acacia.toml"), "[engine.packages]\n").unwrap();
    assert_eq!(
        refresh_native_script_manifest(project.path()).unwrap(),
        NativeScriptManifestRefresh::NoPlugins
    );
    for name in [native_manifest::FILE_NAME, native_manifest::DATA_FILE_NAME] {
        assert!(!scripts.join(name).exists());
    }
}
