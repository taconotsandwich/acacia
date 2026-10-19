use std::path::{Path, PathBuf};

use acacia_import::{HostPluginRole, ProjectImportService};
use acacia_ui_core::compiled::CompiledNodeId;

use super::*;

/// A project holding `sources`, imported the way the editor imports it.
fn imported_project(sources: &[(&str, &str)]) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"editor-ui-documents\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    for (path, contents) in sources {
        let path = project.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }
    let service = import_service(project.path());
    service.import_all().unwrap();
    service.shutdown().unwrap();
    project
}

fn import_service(project_root: &Path) -> ProjectImportService {
    let worker = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker"),
    );
    ProjectImportService::open_with_worker(
        project_root,
        HostPluginRole::Client,
        &ImportTarget::editor(),
        &worker,
    )
    .unwrap()
}

fn asset_id(project_root: &Path, path: &str) -> AssetId {
    ProjectImportStore::open(project_root)
        .unwrap()
        .registry()
        .lookup_by_path(path)
        .unwrap_or_else(|| panic!("the import registered {path}"))
        .id()
}

/// Every text node of `document`, in document order.
fn text_of(document: &CompiledUiDocument) -> String {
    (0..document.nodes().len() as u32)
        .filter_map(|index| document.text(CompiledNodeId::new(index)))
        .collect()
}

#[test]
fn editor_folder_document_loads_by_its_asset_id() {
    let project = imported_project(&[(
        "assets/editor/palette.html",
        "<html><body><button>Paint</button></body></html>",
    )]);
    let id = asset_id(project.path(), "assets/editor/palette.html");

    let document = load_editor_ui_document(project.path(), id).unwrap();

    assert_eq!(text_of(&document), "Paint");
}

#[test]
fn loading_names_an_id_that_is_no_imported_ui_document() {
    let project = imported_project(&[("assets/editor/palette.css", "button { color: red; }")]);
    let stylesheet = asset_id(project.path(), "assets/editor/palette.css");

    let error = load_editor_ui_document(project.path(), stylesheet).unwrap_err();
    assert!(error.contains("assets/editor/palette.css"), "{error}");
    assert!(error.contains("not a UI document"), "{error}");

    let unknown = AssetId::new();
    let error = load_editor_ui_document(project.path(), unknown).unwrap_err();
    assert!(error.contains(&unknown.to_string()), "{error}");
}

#[test]
fn a_changed_document_moves_on_and_loads_its_new_content() {
    let project = imported_project(&[
        (
            "assets/editor/palette.html",
            "<html><body><button>Paint</button></body></html>",
        ),
        (
            "assets/ui/hud.html",
            "<html><body><p>Score</p></body></html>",
        ),
    ]);
    let palette = asset_id(project.path(), "assets/editor/palette.html");
    let hud = asset_id(project.path(), "assets/ui/hud.html");
    let mut documents = EditorUiDocuments::default();
    let loaded = documents.load(project.path(), palette).unwrap();
    assert_eq!(text_of(&loaded.document), "Paint");

    let source = project.path().join("assets/editor/palette.html");
    std::fs::write(&source, "<html><body><button>Erase</button></body></html>").unwrap();
    let service = import_service(project.path());
    service.import_file(&source).unwrap();
    service.shutdown().unwrap();

    documents.refresh_imported_assets(&[hud], &[]);
    assert_eq!(
        documents.revision(palette),
        Some(loaded.revision),
        "only another document changed"
    );
    assert_eq!(
        documents.revision(hud),
        None,
        "the editor never loaded the HUD"
    );
    documents.refresh_imported_assets(&[hud, palette], &[]);
    assert_eq!(documents.revision(palette), Some(loaded.revision + 1));

    let reloaded = documents.load(project.path(), palette).unwrap();
    assert_eq!(reloaded.revision, loaded.revision + 1);
    assert_eq!(text_of(&reloaded.document), "Erase");

    documents.refresh_imported_assets(&[], &[palette]);
    assert_eq!(documents.revision(palette), Some(loaded.revision + 2));
}
