use super::*;
use std::path::Path;

/// The project's attribute and game crates, its turret document, and unless
/// `linked` runs the fixture package editor's drawer, the C# drawer's build.
pub(super) fn build(linked: bool) -> [tempfile::TempDir; 2] {
    let project = tempfile::tempdir().unwrap();
    let build = tempfile::tempdir().unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(1).unwrap();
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
    if !linked {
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
