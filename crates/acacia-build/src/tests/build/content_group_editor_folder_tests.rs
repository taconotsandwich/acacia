/// A project's editor folders hold what its editor code uses, so a player
/// build imports their UI documents through the one document importer and
/// then leaves them out of every content group, while a game document next to
/// them, and a file that is only named `editor`, still ship.
#[test]
fn player_build_compiles_editor_folder_documents_but_leaves_them_out() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "editor-folder-pack-boundary"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-ui"]
"#,
    )
    .unwrap();
    let markup = "<!DOCTYPE html><html><body><button>Paint</button></body></html>";
    for path in [
        "assets/ui/hud.html",
        "assets/ui/editor.html",
        "assets/editor/palette.html",
        "assets/tools/Editor/brushes.html",
    ] {
        let path = project_dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, markup).unwrap();
    }

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let target = ctx.import_target().unwrap();
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let id_of = |path: &str| {
        store
            .registry()
            .lookup_by_path(path)
            .unwrap_or_else(|| panic!("the import registered {path}"))
            .id()
    };
    let shipped = [id_of("assets/ui/hud.html"), id_of("assets/ui/editor.html")];
    let editor_only = [
        id_of("assets/editor/palette.html"),
        id_of("assets/tools/Editor/brushes.html"),
    ];
    for id in editor_only {
        let bytes = store
            .read_output(&target, id)
            .unwrap()
            .expect("the editor-folder document has a compiled output");
        acacia_ui_core::CompiledUIDocument::from_bytes(&bytes)
            .expect("the output is a compiled UI document");
    }

    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap())
            .unwrap();
    for id in shipped {
        assert!(catalog.resolve_id(id).is_some(), "game document {id} left out");
    }
    for id in editor_only {
        assert!(
            catalog.resolve_id(id).is_none(),
            "editor-folder document {id} entered the player catalog"
        );
    }
}
