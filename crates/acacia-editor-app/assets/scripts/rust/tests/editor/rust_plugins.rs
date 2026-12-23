use std::path::Path;

pub(super) fn build(project: &Path, source: &str) {
    let _managed_editor = acacia_editor_host::managed_editor::fixture::managed_editor_dir();
    let editor = project.join("editor");
    std::fs::create_dir_all(editor.join("src")).unwrap();
    acacia_project::cargo_workspace::write_default(project, &["editor"]).unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap();
    std::fs::write(editor.join("Cargo.toml"), format!("[package]\nname = \"rust-panels\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia-editor-rs = {{ path = {:?} }}\nacacia-script-rs = {{ path = {:?} }}\n", crates.join("acacia-editor-rs"), crates.join("acacia-script-rs"))).unwrap();
    std::fs::write(editor.join("src/lib.rs"), source).unwrap();
    let manifest = project.join("acacia.toml");
    let contents =
        std::fs::read_to_string(&manifest)
            .unwrap()
            .replacen("[project]\n", "[project]\nkind = \"tool\"\n", 1)
            + "\n[editor_plugins]\npanels = { path = \"editor\" }\n";
    std::fs::write(manifest, contents).unwrap();
    acacia_editor::project::run_build_scripts_blocking(
        &acacia_editor::project::BuildScriptsParams {
            project_dir: project.into(),
            role: acacia_asset::RuntimeRole::Client,
        },
        &acacia_editor::project::BuildCancelHandle::new(),
        |_| {},
    )
    .unwrap();
}
