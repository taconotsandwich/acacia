use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use super::*;

fn project_without_ui() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"editor-folder-player\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    project
}

#[test]
fn player_build_without_the_ui_package_ignores_editor_folder_documents() {
    let project = project_without_ui();
    let root = project.path();
    let editor_paths = [
        "assets/editor/palette.html",
        "assets/tools/EDITOR/brushes.html",
        "assets/editor/palette.css",
    ];
    for path in editor_paths.into_iter().chain(["assets/message.txt"]) {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        let contents = if path.ends_with("html") {
            r#"<!DOCTYPE html>
<html><head><link rel="stylesheet" href="palette.css"></head><body><button>Paint</button></body></html>"#
        } else if path.ends_with("css") {
            "button { color: red; }"
        } else {
            "Player content"
        };
        std::fs::write(full, contents).unwrap();
    }
    let editor = acacia_import::ProjectImportService::open_with_registry_validation_mode(
        root,
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        acacia_import::RegistryValidationMode::Strict,
        acacia_import::ImportPreparationControl {
            worker: Some(fixture_import_worker_path()),
            ..Default::default()
        },
    )
    .unwrap();
    editor.import_all().unwrap();
    editor.shutdown().unwrap();
    let store = acacia_asset::ProjectImportStore::open(root).unwrap();
    let editor_ids = editor_paths.map(|path| store.registry().lookup_by_path(path).unwrap().id());
    let message = store.registry().lookup_by_path("assets/message.txt").unwrap().id();

    let ctx = BuildContext::new(
        root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let player = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path())).unwrap();
    let catalog = player.catalog_snapshot().unwrap();
    assets::validate_registry_for_build(&ctx, &catalog, store.registry()).unwrap();
    player.validate_registry(store.registry()).unwrap();
    player.reload_importers().unwrap();
    assert!(player.stale_assets().unwrap().is_empty());
    player.shutdown().unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap()).unwrap();
    assert!(catalog.resolve_id(message).is_some());
    for id in editor_ids {
        assert!(
            catalog.resolve_id(id).is_none(),
            "editor asset {id} entered the player catalog"
        );
    }
    let store = acacia_asset::ProjectImportStore::open(root).unwrap();
    assert!(
        store
            .read_output(&acacia_asset::ImportTarget::editor(), editor_ids[0])
            .unwrap()
            .is_some()
    );
}

#[test]
fn player_without_ui_still_rejects_a_game_document_binding() {
    let project = project_without_ui();
    let root = project.path();
    std::fs::create_dir_all(root.join("assets/ui")).unwrap();
    std::fs::write(
        root.join("assets/ui/hud.html"),
        "<!DOCTYPE html><html><body>HUD</body></html>",
    )
    .unwrap();
    let id = AssetId::new();
    write_project_registry(
        root,
        &format!(
            r#"schema = {FIXTURE_REGISTRY_SCHEMA}
[[assets]]
id = "{id}"
path = "assets/ui/hud.html"
key = "project://assets/ui/hud.html"
type_name = "acacia.uicore.compileduidocument"
[assets.importer]
importer_id = "ui-document"
[assets.importer.settings]
"#
        ),
    );
    let ctx = BuildContext::new(
        root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_import(&ctx).unwrap_err().to_string();
    assert!(error.contains("assets/ui/hud.html"), "{error}");
    assert!(error.contains("ui-document"), "{error}");
}
