use super::*;

#[test]
fn game_document_outside_an_editor_folder_stays_unimported_without_the_ui_package() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join("editor");
    std::fs::create_dir(&root).unwrap();
    write_manifest(&root, false);
    let paths = [
        "assets/ui/hud.html",
        "assets/ui/hud.css",
        "assets/ui/editor.html",
        "assets/ui/editor.css",
    ];
    for path in paths {
        let contents = if path.ends_with("html") {
            "<html><body><p>Game</p></body></html>"
        } else {
            "p { color: red; }"
        };
        write_source(&root, path, contents);
    }
    let service =
        support::project_import_service(&root, HostPluginRole::Client, &ImportTarget::editor());
    for path in paths {
        assert!(
            !service
                .has_importer_for_file(std::path::Path::new(path))
                .unwrap(),
            "{path}"
        );
        assert!(
            !service.has_importer_for_file(&root.join(path)).unwrap(),
            "{path}"
        );
    }
    assert!(service.import_all().unwrap().is_empty());
    service.shutdown().unwrap();
    assert!(
        ProjectImportStore::open(&root)
            .unwrap()
            .registry()
            .all_entries()
            .is_empty()
    );
}

#[test]
fn ui_package_round_trip_preserves_game_document_ids_and_skips_them_while_disabled() {
    let project = project(false);
    let root = project.path();
    let editor = "assets/editor/palette.html";
    let game = "assets/ui/hud.html";
    let css = "assets/ui/hud.css";
    for path in [editor, game] {
        write_source(
            root,
            path,
            "<html><body><button>Paint</button></body></html>",
        );
    }
    write_source(root, css, "button { color: red; }");
    let target = ImportTarget::editor();
    let service =
        acacia_import::ProjectImportService::open_with_worker_and_registry_validation_mode(
            root,
            HostPluginRole::Client,
            &target,
            &support::fixture_worker_path(),
            acacia_import::RegistryValidationMode::TolerateUnbound,
        )
        .unwrap();
    service.import_all().unwrap();
    let store = ProjectImportStore::open(root).unwrap();
    let editor_id = store.registry().lookup_by_path(editor).unwrap().id();

    write_manifest(root, true);
    service.reload_importers().unwrap();
    let imported = service.import_all().unwrap();
    assert!(
        imported
            .iter()
            .any(|outcome| outcome.source_path == "ui/hud.html" && outcome.executed)
    );
    let store = ProjectImportStore::open(root).unwrap();
    let game_entry = store.registry().lookup_by_path(game).unwrap().clone();
    let css_entry = store.registry().lookup_by_path(css).unwrap().clone();
    let game_id = game_entry.id();
    let css_id = css_entry.id();
    let manifest = store.manifest(&target).unwrap();
    let game_record = manifest.get(game_entry.key()).unwrap().clone();
    let css_record = manifest.get(css_entry.key()).unwrap().clone();
    assert!(store.read_output(&target, game_id).unwrap().is_some());
    assert!(store.read_output(&target, css_id).unwrap().is_some());

    write_manifest(root, false);
    service.reload_importers().unwrap();
    write_source(
        root,
        game,
        "<html><body><button>Updated</button></body></html>",
    );
    write_source(root, css, "button { color: blue; }");
    let imported = service.import_all().unwrap();
    assert!(
        imported
            .iter()
            .all(|outcome| { outcome.asset_id != game_id && outcome.asset_id != css_id })
    );
    let store = ProjectImportStore::open(root).unwrap();
    assert_eq!(store.registry().lookup_by_path(game), Some(&game_entry));
    assert_eq!(store.registry().lookup_by_path(css), Some(&css_entry));
    let manifest = store.manifest(&target).unwrap();
    assert_eq!(manifest.get(game_entry.key()), Some(&game_record));
    assert_eq!(manifest.get(css_entry.key()), Some(&css_record));
    assert!(store.read_output(&target, game_id).unwrap().is_some());
    assert!(store.read_output(&target, css_id).unwrap().is_some());
    assert_eq!(service.skipped_unbound_asset_paths().unwrap(), [css, game]);
    assert!(service.stale_assets().unwrap().is_empty());
    assert_eq!(
        store.registry().lookup_by_path(editor).unwrap().id(),
        editor_id
    );
    assert!(store.read_output(&target, editor_id).unwrap().is_some());

    write_manifest(root, true);
    service.reload_importers().unwrap();
    assert!(service.stale_assets().unwrap().contains(&game_id));
    assert!(service.stale_assets().unwrap().contains(&css_id));
    let imported = service.import_all().unwrap();
    let reimported = imported
        .iter()
        .find(|outcome| outcome.source_path == "ui/hud.html" && outcome.executed)
        .expect("enabling UI again imports the game document");
    let store = ProjectImportStore::open(root).unwrap();
    assert_eq!(store.registry().lookup_by_path(game).unwrap().id(), game_id);
    assert_eq!(reimported.asset_id, game_id);
    assert!(
        imported
            .iter()
            .any(|outcome| outcome.asset_id == css_id && outcome.executed)
    );
    assert_eq!(store.registry().lookup_by_path(css), Some(&css_entry));
    assert!(
        store
            .read_output(&target, reimported.asset_id)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        store.read_output(&target, css_id).unwrap().unwrap(),
        b"button { color: blue; }"
    );
    service.shutdown().unwrap();
}
