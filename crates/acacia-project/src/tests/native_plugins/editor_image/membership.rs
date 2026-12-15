use super::*;

#[test]
fn editor_plugin_must_belong_to_the_project_workspace() {
    let project = tempfile::tempdir().unwrap();
    for name in ["unrelated", "plugin"] {
        let directory = project.path().join(name);
        std::fs::create_dir_all(directory.join("src")).unwrap();
        std::fs::write(
            directory.join("Cargo.toml"),
            format!("[package]\nname = '{name}'\nversion = '0.0.0'\nedition = '2021'\n"),
        )
        .unwrap();
        std::fs::write(directory.join("src/lib.rs"), "").unwrap();
    }
    let manifest = ProjectManifest::from_toml("[project]\nname = 'membership'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n[editor_plugins.plugin]\npath = 'plugin'\n").unwrap();
    crate::cargo_workspace::write_default(project.path(), &["unrelated"]).unwrap();
    let engine = super::super::EngineSource::editor_root().unwrap();
    let error = validate_project_members(project.path(), &engine, &manifest, &|| false).unwrap_err();
    assert!(
        matches!(&error, EditorImageError::PluginNotWorkspaceMember { key, .. } if key == "plugin"),
        "{error}"
    );
    crate::cargo_workspace::write_default(project.path(), &["unrelated", "plugin"]).unwrap();
    validate_project_members(project.path(), &engine, &manifest, &|| false).unwrap();
}
