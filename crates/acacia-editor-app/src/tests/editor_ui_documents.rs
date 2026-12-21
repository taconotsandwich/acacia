use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_import::{ArtifactChangeKind, ProjectImportService};
use acacia_ui_core::node_document::UINodeKind;

use super::*;

use acacia_editor_host::editor_services::{EditorServices, fixture::install_linked_editors as install_linked};
use acacia_editor_rs::LinkedEditors;
use std::{collections::BTreeSet, rc::Rc};
extern crate acacia_package_editor_fixture;

const FIXTURE_PLUGIN: &str = "acacia_package_editor_fixture";
const FIXTURE_DOCUMENT: &str = "package://fixture-package/panel.html";

fn assert_not_embedded(error: &EditorUIDocumentError, uri: &str) {
    assert!(
        matches!(
            error,
            EditorUIDocumentError::PackageAsset(source)
                if matches!(
                    source.as_ref(),
                    acacia_editor_host::editor_services::ExtensionServiceError::PackageAsset(
                        acacia_editor_rs::PackageAssetError::NotEmbedded { uri: embedded },
                    ) if embedded == uri
                )
        ),
        "{uri}: {error}"
    );
}

fn linked_services(project: &Path) -> Rc<EditorServices> {
    crate::initialize_editor_registry();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"linked-editor\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("linked-editor", project.display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    acacia_editor_host::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(state),
    )
}
#[test]
fn a_package_document_loads_only_while_its_package_editor_runs() {
    let project = tempfile::tempdir().unwrap();
    let services = linked_services(project.path());
    install_linked(&services, project.path(), &[]);
    let error = load_window_document(&services, FIXTURE_DOCUMENT, None).err().unwrap();
    assert_not_embedded(&error, FIXTURE_DOCUMENT);

    let wanted = BTreeSet::from([FIXTURE_PLUGIN.to_owned()]);
    let (active, missing) = {
        let available = acacia_editor_rs::LinkedEditorSession::default()
            .plugins()
            .into_iter()
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        (
            wanted.intersection(&available).cloned().collect::<BTreeSet<_>>(),
            wanted.difference(&available).cloned().collect::<BTreeSet<_>>(),
        )
    };
    assert!(
        missing.is_empty(),
        "the linked asset-only package is available: {missing:?}"
    );
    let active: Vec<_> = active.iter().map(String::as_str).collect();
    install_linked(&services, project.path(), &active);
    let (id, _) = load_window_document(&services, FIXTURE_DOCUMENT, None)
        .unwrap()
        .unwrap();
    assert_eq!(id, acacia_core::AssetId::from_stable_name(FIXTURE_DOCUMENT));
    assert!(
        load_window_document(&services, FIXTURE_DOCUMENT, Some((id, 0)))
            .unwrap()
            .is_none()
    );
    for missing in [
        "package://fixture-package/missing.html",
        "package://another-package/panel.html",
    ] {
        let error = load_window_document(&services, missing, None).err().unwrap();
        assert_not_embedded(&error, missing);
    }

    install_linked(&services, project.path(), &[]);
    assert!(load_window_document(&services, FIXTURE_DOCUMENT, None).is_err());
    assert!(
        load_window_document(&services, FIXTURE_DOCUMENT, Some((id, 0))).is_err(),
        "an unchanged document still requires its package to be enabled"
    );
    services.shutdown_with_host();
}

fn load_editor_ui_document(project: &Path, id: AssetId) -> Result<NodeAsset, EditorUIDocumentError> {
    EditorUIDocuments::default()
        .load(project, id)
        .map(|loaded| loaded.document)
        .map_err(|failure| *failure.error)
}

/// A project holding `sources`, imported the way the editor imports it.
fn imported_project(sources: &[(&str, &str)], ui_package: bool) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    let packages = if ui_package { "\"acacia-ui\"" } else { "" };
    std::fs::write(
        project.path().join("acacia.toml"),
        format!("[project]\nname = \"editor-ui-documents\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [{packages}]\n"),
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
    ProjectImportService::open_with_worker(project_root, RuntimeRole::Client, &ImportTarget::editor(), &worker).unwrap()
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
fn text_of(document: &NodeAsset) -> String {
    let parsed = UINodeDocument::from_node_asset(document).unwrap();
    parsed
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Text(text) => Some(text.as_str()),
            UINodeKind::Element(_) => None,
        })
        .collect()
}

#[test]
fn editor_folder_document_loads_by_its_asset_id() {
    for ui_package in [true, false] {
        let project = imported_project(
            &[(
                "assets/editor/palette.html",
                "<!DOCTYPE html><html><body><button>Paint</button></body></html>",
            )],
            ui_package,
        );
        let id = asset_id(project.path(), "assets/editor/palette.html");

        let document = load_editor_ui_document(project.path(), id).unwrap();

        assert_eq!(text_of(&document), "Paint");
    }
}

/// Publish `bytes` as the editor's output of `id` under the same import, as
/// an engine that wrote another shape would have left it, and answer the
/// digest of the bytes.
fn make_output_stale(project_root: &Path, id: AssetId, bytes: &[u8]) -> acacia_asset::Sha256Digest {
    let target = ImportTarget::editor();
    let mut record = ProjectImportStore::open(project_root)
        .unwrap()
        .manifest(&target)
        .and_then(|manifest| manifest.record_for_output(id))
        .unwrap()
        .clone();
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join("stale.bin");
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let stale = prepared.outputs().next().unwrap().object_sha256().clone();
    record.outputs[0].object_sha256 = stale.clone();
    write.manifest_mut(&target).upsert(record).unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    stale
}

#[test]
fn a_document_that_does_not_decode_names_its_output_for_an_import_from_source() {
    let project = imported_project(
        &[(
            "assets/editor/palette.html",
            "<!DOCTYPE html><html><body><button>Paint</button></body></html>",
        )],
        true,
    );
    let id = asset_id(project.path(), "assets/editor/palette.html");
    let stale = make_output_stale(project.path(), id, b"compiled by an older engine");

    let Err(failure) = read_editor_ui_document(project.path(), id, false) else {
        panic!("a document an older engine wrote does not decode");
    };

    assert!(
        matches!(
            failure.error.as_ref(),
            EditorUIDocumentError::DecodeDocument { path, .. } if path.ends_with("assets/editor/palette.html")
        ),
        "{}",
        failure.error
    );
    let failed = failure
        .undecodable
        .expect("an output that does not decode names its load");
    assert_eq!((failed.asset_id, failed.object_sha256), (id, stale));
    assert_eq!(failed.message, failure.error.to_string());
}

#[test]
fn a_linked_stylesheet_that_does_not_decode_names_its_output_for_an_import_from_source() {
    let project = imported_project(
        &[
            ("assets/editor/palette.css", "button { color: red; }"),
            (
                "assets/editor/palette.html",
                r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="palette.css"></head><body></body></html>"#,
            ),
        ],
        true,
    );
    let document = asset_id(project.path(), "assets/editor/palette.html");
    let stylesheet = asset_id(project.path(), "assets/editor/palette.css");
    let stale = make_output_stale(project.path(), stylesheet, &[0xff, 0xfe]);

    let Err(failure) = read_editor_ui_document(project.path(), document, true) else {
        panic!("a stylesheet that is not UTF-8 does not load");
    };

    assert!(
        matches!(
            failure.error.as_ref(),
            EditorUIDocumentError::StylesheetNotUtf8 { id, .. } if *id == stylesheet
        ),
        "{}",
        failure.error
    );
    let failed = failure
        .undecodable
        .expect("a stylesheet that does not decode names its load");
    assert_eq!((failed.asset_id, failed.object_sha256), (stylesheet, stale));
    assert_eq!(failed.message, failure.error.to_string());
}

#[test]
fn loading_names_an_id_that_is_no_imported_ui_document() {
    let project = imported_project(&[("assets/editor/palette.css", "button { color: red; }")], true);
    let stylesheet = asset_id(project.path(), "assets/editor/palette.css");

    let error = load_editor_ui_document(project.path(), stylesheet).unwrap_err();
    assert!(
        matches!(
            &error,
            EditorUIDocumentError::NotUIDocument { path, .. } if path.ends_with("assets/editor/palette.css")
        ),
        "{error}"
    );

    let unknown = AssetId::new();
    let error = load_editor_ui_document(project.path(), unknown).unwrap_err();
    assert!(
        matches!(&error, EditorUIDocumentError::AssetNotInProject { id } if *id == unknown),
        "{error}"
    );
}

#[test]
fn a_changed_document_moves_on_and_loads_its_new_content() {
    let project = imported_project(
        &[
            (
                "assets/editor/palette.html",
                "<!DOCTYPE html><html><body><button>Paint</button></body></html>",
            ),
            (
                "assets/ui/hud.html",
                "<!DOCTYPE html><html><body><p>Score</p></body></html>",
            ),
        ],
        true,
    );
    let palette = asset_id(project.path(), "assets/editor/palette.html");
    let hud = asset_id(project.path(), "assets/ui/hud.html");
    let mut documents = EditorUIDocuments::default();
    let loaded = documents.load(project.path(), palette).unwrap();
    assert_eq!(text_of(&loaded.document), "Paint");

    let source = project.path().join("assets/editor/palette.html");
    std::fs::write(
        &source,
        "<!DOCTYPE html><html><body><button>Erase</button></body></html>",
    )
    .unwrap();
    let service = import_service(project.path());
    service.import_file(&source).unwrap();
    service.shutdown().unwrap();

    documents.refresh_imported_assets(&[hud], &[]);
    assert_eq!(
        documents.revision(palette),
        Some(loaded.revision),
        "only another document changed"
    );
    assert_eq!(documents.revision(hud), None, "the editor never loaded the HUD");
    documents.refresh_imported_assets(&[hud, palette], &[]);
    assert_eq!(documents.revision(palette), Some(loaded.revision + 1));

    let reloaded = documents.load(project.path(), palette).unwrap();
    assert_eq!(reloaded.revision, loaded.revision + 1);
    assert_eq!(text_of(&reloaded.document), "Erase");

    documents.refresh_imported_assets(&[], &[palette]);
    assert_eq!(documents.revision(palette), Some(loaded.revision + 2));
}

/// A window applies the stylesheets its document links, so editing one moves
/// on every loaded document that links it, from whichever folder, and no
/// other document.
#[test]
fn an_edited_stylesheet_moves_on_every_document_that_links_it() {
    for ui_package in [true, false] {
        edited_stylesheet_moves_on_linked_documents(ui_package);
    }
}

fn edited_stylesheet_moves_on_linked_documents(ui_package: bool) {
    let project = imported_project(
        &[
            ("assets/editor/palette.css", "button { color: red; }"),
            (
                "assets/editor/palette.html",
                r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="palette.css"></head><body><button>Paint</button></body></html>"#,
            ),
            (
                "assets/editor/tools/brushes.html",
                r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="../palette.css"></head><body><button>Brush</button></body></html>"#,
            ),
            (
                "assets/editor/layers.html",
                "<!DOCTYPE html><html><body><button>Layer</button></body></html>",
            ),
        ],
        ui_package,
    );
    let root = project.path();
    let stylesheet = asset_id(root, "assets/editor/palette.css");
    let linking = [
        asset_id(root, "assets/editor/palette.html"),
        asset_id(root, "assets/editor/tools/brushes.html"),
    ];
    let layers = asset_id(root, "assets/editor/layers.html");
    let mut documents = EditorUIDocuments::default();
    for id in linking.into_iter().chain([layers]) {
        assert_eq!(documents.load(root, id).unwrap().revision, 0);
    }

    let source = root.join("assets/editor/palette.css");
    std::fs::write(&source, "button { color: blue; }").unwrap();
    let service = import_service(root);
    let outcome = service.import_file(&source).unwrap();
    service.shutdown().unwrap();
    let changed: Vec<AssetId> = outcome
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind != ArtifactChangeKind::Unchanged)
        .map(|artifact| artifact.asset_id)
        .collect();
    assert_eq!(changed, [stylesheet], "the import changed the stylesheet");
    assert_eq!(
        ProjectImportStore::open(root)
            .unwrap()
            .read_output(&ImportTarget::editor(), stylesheet)
            .unwrap()
            .unwrap(),
        b"button { color: blue; }",
    );

    documents.refresh_imported_assets(&changed, &[]);
    for id in linking {
        assert_eq!(
            documents.revision(id),
            Some(1),
            "a document that links the stylesheet stayed put"
        );
        assert_eq!(documents.load(root, id).unwrap().revision, 1);
    }
    assert_eq!(
        documents.revision(layers),
        Some(0),
        "a document that links no stylesheet moved on"
    );

    documents.refresh_imported_assets(&[], &[stylesheet]);
    for id in linking {
        assert_eq!(documents.revision(id), Some(2));
    }
}
