use super::*;
use std::path::Path;

pub(super) fn build(rust: bool) -> [tempfile::TempDir; 2] {
    let project = tempfile::tempdir().unwrap();
    let build = tempfile::tempdir().unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap();
    std::fs::write(project.path().join("acacia.toml"), "[project]\nname = \"drawers\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n[native_plugins]\ngame = {path = \"game\", importers = false}\n").unwrap();
    let attributes = project.path().join("attributes");
    std::fs::create_dir_all(attributes.join("src")).unwrap();
    std::fs::write(attributes.join("Cargo.toml"), format!("[package]\nname = \"drawer-attributes\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia = {{path = {:?}, default-features = false, features = [\"script\"]}}\n", crates.join("acacia"))).unwrap();
    std::fs::write(attributes.join("src/lib.rs"), include_str!("attributes.rs")).unwrap();
    let game = project.path().join("game");
    std::fs::create_dir_all(game.join("src")).unwrap();
    std::fs::write(game.join("Cargo.toml"), format!("[package]\nname = \"drawer-game\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia = {{path = {:?}, default-features = false, features = [\"std\", \"script\"]}}\ndrawer-attributes = {{path = \"../attributes\"}}\n", crates.join("acacia"))).unwrap();
    std::fs::write(game.join("src/lib.rs"), include_str!("game.rs")).unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["attributes", "game"]).unwrap();
    fixture::build_rust_project_metadata(project.path()).unwrap();
    fixture::refresh_native_script_manifest(project.path()).unwrap();
    if rust {
        let editor = project.path().join("editor");
        std::fs::create_dir_all(editor.join("src")).unwrap();
        std::fs::write(editor.join("Cargo.toml"), format!("[package]\nname = \"native-drawers\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia-editor-rs = {{path = {:?}}}\nacacia-script-rs = {{path = {:?}}}\ndrawer-attributes = {{path = \"../attributes\"}}\n", crates.join("acacia-editor-rs"), crates.join("acacia-script-rs"))).unwrap();
        std::fs::write(editor.join("src/lib.rs"), include_str!("drawer.rs")).unwrap();
        let manifest = project.path().join("acacia.toml");
        let text =
            std::fs::read_to_string(&manifest)
                .unwrap()
                .replacen("[project]\n", "[project]\nkind = \"tool\"\n", 1)
                + "\n[editor_plugins]\ndrawers = {path = \"editor\"}\n";
        std::fs::write(manifest, text).unwrap();
        acacia_project::cargo_workspace::write_default(project.path(), &["attributes", "game", "editor"]).unwrap();
        acacia_editor::project::run_build_scripts_blocking(
            &acacia_editor::project::BuildScriptsParams {
                project_dir: project.path().into(),
                role: acacia_asset::RuntimeRole::Client,
            },
            &acacia_editor::project::BuildCancelHandle::new(),
            |_| {},
        )
        .unwrap();
    } else {
        let csproj = fixture::fixture_project(&fixture::managed_editor_dir())
            .lines()
            .filter(|line| !line.contains("<Analyzer "))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(build.path().join("fixture.csproj"), csproj).unwrap();
        std::fs::write(build.path().join("Drawers.cs"), include_str!("drawer.cs")).unwrap();
        fixture::dotnet_build(&build.path().join("fixture.csproj"), build.path(), &[]);
    }
    std::fs::create_dir_all(project.path().join("assets/editor")).unwrap();
    std::fs::write(
        project.path().join("assets/editor/Turret.html"),
        include_str!("../component_guis/Turret.html"),
    )
    .unwrap();
    let worker = std::path::PathBuf::from(std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH").unwrap());
    let imports = acacia_import::ProjectImportService::open_with_worker(
        project.path(),
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();
    [project, build]
}
