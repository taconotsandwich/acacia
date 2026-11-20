use std::fs;

use super::*;

/// A project whose `sample` crate declares `crate_type` and carries `sample`'s
/// `editor` flag, next to a `runtime` crate no one opted in.
fn write_project(project: &Path, editor: bool, crate_type: &str) -> ProjectManifest {
    for (key, crate_type) in [("sample", crate_type), ("runtime", "cdylib")] {
        let crate_dir = project.join("plugins").join(key);
        fs::create_dir_all(crate_dir.join("src")).unwrap();
        fs::write(
            crate_dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{key}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"{crate_type}\"]\n"
            ),
        )
        .unwrap();
        fs::write(crate_dir.join("src/lib.rs"), "").unwrap();
    }
    crate::cargo_workspace::write_default(project, &["plugins/*"]).unwrap();
    write_manifest(project, editor)
}

fn write_manifest(project: &Path, editor: bool) -> ProjectManifest {
    fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"editor-native\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\nsample = {{ path = \"plugins/sample\", importers = false, editor = {editor} }}\nruntime = {{ path = \"plugins/runtime\", importers = false }}\n"
        ),
    )
    .unwrap();
    ProjectManifest::load(project).unwrap()
}

#[test]
fn publishes_only_the_plugins_opted_in() {
    let project = tempfile::tempdir().unwrap();
    let manifest = write_project(project.path(), true, "cdylib");

    let image = build(project.path(), &manifest, &|| false)
        .unwrap()
        .unwrap();

    assert_eq!(image.plugins.len(), 1);
    assert_eq!(image.plugins[0].key, "sample");
    assert!(image.plugins[0].library.is_file());
    assert_eq!(
        EditorNativeImage::load(project.path()).unwrap(),
        Some(image)
    );
}

#[test]
fn an_unchanged_plugin_keeps_its_library_path() {
    let project = tempfile::tempdir().unwrap();
    let manifest = write_project(project.path(), true, "cdylib");

    let first = build(project.path(), &manifest, &|| false)
        .unwrap()
        .unwrap();
    let second = build(project.path(), &manifest, &|| false)
        .unwrap()
        .unwrap();

    assert_eq!(first.plugins, second.plugins);
}

#[test]
fn nothing_is_published_without_an_opt_in() {
    let project = tempfile::tempdir().unwrap();
    let manifest = write_project(project.path(), false, "cdylib");

    assert_eq!(build(project.path(), &manifest, &|| false).unwrap(), None);
    assert_eq!(EditorNativeImage::load(project.path()).unwrap(), None);
    assert!(!pointer(project.path()).exists());
}

#[test]
fn an_unbuilt_project_has_no_image_yet() {
    let project = tempfile::tempdir().unwrap();
    write_project(project.path(), true, "cdylib");

    assert_eq!(EditorNativeImage::load(project.path()).unwrap(), None);
}

#[test]
fn a_plugin_without_a_dynamic_library_is_refused() {
    let project = tempfile::tempdir().unwrap();
    let manifest = write_project(project.path(), true, "rlib");

    let error = build(project.path(), &manifest, &|| false).unwrap_err();

    assert!(
        matches!(&error, NativePluginError::MissingEditorCdylib { plugin, .. } if plugin == "sample"),
        "{error}"
    );
}

#[test]
fn an_image_of_other_plugins_asks_for_a_rebuild() {
    let project = tempfile::tempdir().unwrap();
    let manifest = write_project(project.path(), true, "cdylib");
    build(project.path(), &manifest, &|| false).unwrap();

    fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"editor-native\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\nsample = { path = \"plugins/sample\", importers = false, editor = true }\nruntime = { path = \"plugins/runtime\", importers = false, editor = true }\n",
    )
    .unwrap();

    assert!(
        EditorNativeImage::load(project.path())
            .unwrap_err()
            .contains("rebuild")
    );
}

#[test]
fn opting_out_stops_the_published_image_loading() {
    let project = tempfile::tempdir().unwrap();
    let manifest = write_project(project.path(), true, "cdylib");
    build(project.path(), &manifest, &|| false).unwrap();

    write_manifest(project.path(), false);

    assert_eq!(EditorNativeImage::load(project.path()).unwrap(), None);
}
