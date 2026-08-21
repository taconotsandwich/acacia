use super::*;

#[test]
fn imports_assets_through_the_project_service() {
    let project = tempfile::tempdir().expect("project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"import-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .expect("write project manifest");
    let assets = project.path().join("assets");
    std::fs::create_dir_all(&assets).expect("create assets");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-fbx/tests/fixtures/red_diffuse.png"),
        assets.join("red.png"),
    )
    .expect("copy image");
    let worker = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
    let target = ImportTarget::standard("linux", ImportRole::Client).expect("test import target");
    let import_service = ProjectImportService::open_with_worker(
        project.path(),
        HostPluginRole::Client,
        &target,
        Path::new(&worker),
    )
    .expect("open fixture import service");

    assert_eq!(import_project(&import_service).expect("import assets"), 1);

    let store = acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
    assert!(store.manifest(&target).is_some());
    assert!(store.registry().lookup_by_path("assets/red.png").is_some());
}
