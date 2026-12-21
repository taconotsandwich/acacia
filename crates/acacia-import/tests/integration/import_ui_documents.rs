use acacia_asset::{ImportTarget, ProjectImportStore, RuntimeRole};
use acacia_ui_core::{UINodeDocument, node_document::UINodeKind};

use crate::support;

#[path = "import_ui_documents/package_changes.rs"]
mod package_changes;

fn project(ui_package: bool) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), ui_package);
    project
}

fn write_manifest(root: &std::path::Path, ui_package: bool) {
    let packages = if ui_package { "\"acacia-ui\"" } else { "" };
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            concat!(
                "[project]\nname = \"editor-documents\"\n",
                "[engine]\nversion = \"acacia-test-engine\"\n",
                "[engine.packages]\nenabled = [{packages}]\n",
            ),
            packages = packages
        ),
    )
    .unwrap();
}

fn write_source(root: &std::path::Path, path: &str, contents: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

#[test]
fn editor_folder_document_imports_without_the_ui_package() {
    let project = project(false);
    let path = "assets/tools/EdItOr/palette.html";
    write_source(
        project.path(),
        path,
        "<!DOCTYPE html><html><body><button>Paint</button></body></html>",
    );
    let target = ImportTarget::editor();
    let service = support::project_import_service(project.path(), RuntimeRole::Client, &target);
    service.import_all().unwrap();
    service.shutdown().unwrap();

    let store = ProjectImportStore::open(project.path()).unwrap();
    let entry = store.registry().lookup_by_path(path).unwrap();
    assert_eq!(entry.importer().unwrap().importer_id(), "ui-document");
    let bytes = store.read_output(&target, entry.id()).unwrap().unwrap();
    let (_asset, document) = UINodeDocument::from_node_bytes(&bytes).unwrap();
    let text: String = document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Text(text) => Some(text.as_str()),
            UINodeKind::Element(_) => None,
        })
        .collect();
    assert_eq!(text, "Paint");
}
