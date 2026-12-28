use super::*;
use acacia_api_manifest::{NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE};

#[test]
fn an_unbuilt_project_preserves_metadata_without_resolving_plugin_sources() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("test-project.acaprj"),
        "[engine.packages]\n[native_plugins]\ngame = { path = \"not-present-yet\", importers = false }\n",
    )
    .unwrap();
    let scripts = acacia_paths::editor_scripts_native_dir(project.path());
    std::fs::create_dir_all(&scripts).unwrap();
    for name in [NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE] {
        std::fs::write(scripts.join(name), "previous metadata").unwrap();
    }
    assert_eq!(
        refresh_native_script_manifest(project.path()).unwrap(),
        NativeScriptManifestRefresh::NotBuilt { plugin: "game".into() }
    );
    for name in [NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE] {
        assert_eq!(
            std::fs::read_to_string(scripts.join(name)).unwrap(),
            "previous metadata"
        );
    }
    std::fs::write(project.path().join("test-project.acaprj"), "[engine.packages]\n").unwrap();
    assert_eq!(
        refresh_native_script_manifest(project.path()).unwrap(),
        NativeScriptManifestRefresh::NoPlugins
    );
    for name in [NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE] {
        assert!(!scripts.join(name).exists());
    }
}

#[test]
fn an_unbuilt_project_whose_plugins_name_no_script_api_reports_nothing_to_wait_for() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("test-project.acaprj"),
        "[engine.packages]\n[native_plugins]\nprobe = { path = \"probe\", importers = false, editor = true }\n",
    )
    .unwrap();
    let plugin = project.path().join("probe");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n[dependencies]\nacacia-dylib = { path = \"../dylib\" }\n",
    )
    .unwrap();
    let scripts = acacia_paths::editor_scripts_native_dir(project.path());
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join(NATIVE_BEHAVIOR_MANIFEST_FILE), "previous metadata").unwrap();

    assert_eq!(
        refresh_native_script_manifest(project.path()).unwrap(),
        NativeScriptManifestRefresh::NoScripts
    );
    assert_eq!(
        std::fs::read_to_string(scripts.join(NATIVE_BEHAVIOR_MANIFEST_FILE)).unwrap(),
        "previous metadata"
    );
}
