use super::*;

#[test]
fn selected_import_role_sets_target_and_host_plugin_policy() {
    let editor = ImportTarget::for_role("linux", ImportRole::Editor).unwrap();
    let client = ImportTarget::for_role("linux", ImportRole::Client).unwrap();
    let server = ImportTarget::for_role("linux", ImportRole::Server).unwrap();

    assert_eq!(editor.texture_format(), acacia_asset::TextureFormatOverride::Original);
    assert_eq!(client.texture_format(), acacia_asset::TextureFormatOverride::Bc);
    assert_eq!(server.texture_format(), acacia_asset::TextureFormatOverride::Bc);
    assert_eq!(host_plugin_role(editor.role()), HostPluginRole::Client);
    assert_eq!(host_plugin_role(client.role()), HostPluginRole::Client);
    assert_eq!(host_plugin_role(server.role()), HostPluginRole::Server);
}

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
    let import_service =
        ProjectImportService::open_with_worker(project.path(), HostPluginRole::Client, &target, Path::new(&worker))
            .expect("open fixture import service");

    let (imported, report) = import_service.import_all_report().expect("import assets");
    assert_eq!(imported.len(), 1);
    assert_eq!(report.executed_count, 1);
    assert!(report.total_ms >= 0.0);

    let store = acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
    assert!(store.manifest(&target).is_some());
    assert!(store.registry().lookup_by_path("assets/red.png").is_some());
}
