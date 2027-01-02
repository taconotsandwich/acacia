use super::*;
use acacia_asset::ImportExecuteRequest;
use acacia_core::{Asset, AssetId};
use acacia_node::NodeAsset;
use acacia_ui_core::node_document::{UINodeDocument, UINodeKind};
use std::collections::BTreeMap;
use std::fs;

fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
    acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn temp() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("ui-document-importer-test-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

/// Import `markup` as `ui.html` and return what the importer produced.
fn import(markup: &str) -> Result<(UINodeDocument, String), String> {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("ui.html");
    fs::write(&source, markup).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = UIDocumentImporter.execute(&ctx, &mut ()).map_err(|err| err.to_string());
    let imported = result.map(|result| {
        let output = &result.outputs[0];
        assert_eq!(output.type_name, NodeAsset::TYPE_NAME);
        let bytes = fs::read(&output.output_path).expect("read cache");
        let (asset, document) = UINodeDocument::from_node_bytes(&bytes).expect("the import wrote a UI node document");
        assert_eq!(
            acacia_node::engine::node_asset_file(&asset).header.format_version,
            acacia_node::NODE_FILE_FORMAT
        );
        (document, output.type_name.clone())
    });

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
    imported
}

#[test]
fn writes_the_node_document_the_runtime_mounts() {
    let (document, type_name) = import(
        "<!DOCTYPE html><html><body><div id=\"root\" acacia-id=\"root\" style=\"color: red\">hi</div>\
         <style>.a { width: 8px; }</style></body></html>",
    )
    .expect("the document compiles");

    assert_eq!(type_name, NodeAsset::TYPE_NAME);
    let root = document
        .element_by_local_id("root")
        .expect("the authored identity is resolved at import");
    let element = document.element(root).expect("the identity names an element");
    assert_eq!(element.tag, "div");
    assert_eq!(
        element.dom_id.as_deref(),
        Some("root"),
        "the id attribute is a typed slot, not an attribute string"
    );
    assert_eq!(
        element.inline_declarations().len(),
        1,
        "the style attribute is validated at import"
    );
    let sheets = document.parse_inline_stylesheets();
    assert_eq!(sheets[0].rules.len(), 1);
    assert_eq!(document.source_line(root), Some(1));
}

#[test]
fn an_undeclared_element_fails_the_import_on_its_authored_line() {
    let error = import("<!DOCTYPE html><html><body>\n<div>ok</div>\n<marquee>no</marquee>\n</body></html>")
        .expect_err("no package declares <marquee>");

    assert!(
        error.contains("line 3") && error.contains("marquee"),
        "the diagnostic names the authored line: {error}"
    );
}

#[test]
fn dropped_css_fails_the_import_on_its_authored_line() {
    let error = import("<!DOCTYPE html><html><body>\n<style>\n.a { colour: red; }\n</style>\n</body></html>")
        .expect_err("a property the engine does not implement is not silently dropped");

    assert!(
        error.contains("line 3") && error.contains("colour"),
        "the diagnostic names the authored line: {error}"
    );
}

#[test]
fn declares_html_extension_and_algorithm_version() {
    let importer = UIDocumentImporter;
    assert_eq!(importer.metadata().extensions, &["html"]);
    assert_eq!(importer.metadata().algorithm_version, ALGORITHM_VERSION);
}

#[test]
fn component_sources_are_declared_inputs_and_reimported_into_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("main.html");
    let component = root.join("badge.html");
    fs::write(
        &source,
        "<!DOCTYPE html><link rel=acacia-component href=badge.html><x-badge></x-badge>",
    )
    .unwrap();
    let write_component = |text: &str| {
        fs::write(
            &component,
            format!("<acacia-component name=x-badge><span>{text}</span></acacia-component>"),
        )
        .unwrap()
    };
    write_component("before");
    let key = acacia_asset::AssetKey::project("assets/main.html").unwrap();
    let asset = key.deterministic_id();
    let request = acacia_asset::ImportAnalyzeRequest::new(
        asset,
        key.clone(),
        source.to_string_lossy(),
        root.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(key, asset)]),
    )
    .unwrap();
    let analysis = UIDocumentImporter.analyze(&request).unwrap();
    assert_eq!(analysis.source_inputs(), std::slice::from_ref(&component));
    analysis.validate_for(&request).unwrap();
    let context = make_ctx(&root.join("cache"), &source);
    let imported_text = || {
        let result = UIDocumentImporter.execute(&context, &mut ()).unwrap();
        let (_, document) =
            UINodeDocument::from_node_bytes(&fs::read(&result.outputs[0].output_path).unwrap()).unwrap();
        document
            .nodes
            .iter()
            .filter_map(|node| match &node.kind {
                UINodeKind::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(imported_text(), ["before"]);
    write_component("after");
    assert_eq!(imported_text(), ["after"]);
}

/// Two checkouts of one project publish one baseline, so nothing in the bytes
/// may depend on where the project lives: every file is named by its key.
#[test]
fn the_compiled_document_names_its_files_by_project_key_from_any_checkout() {
    let import_from = |checkout: &Path| {
        let assets = checkout.join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(
            assets.join("main.html"),
            "<!DOCTYPE html><link rel=acacia-component href=badge.html>\n<x-badge></x-badge>",
        )
        .unwrap();
        fs::write(
            assets.join("badge.html"),
            "<acacia-component name=x-badge><span>hi</span></acacia-component>",
        )
        .unwrap();
        let context = make_ctx(&checkout.join("cache"), &assets.join("main.html"));
        let result = UIDocumentImporter.execute(&context, &mut ()).unwrap();
        fs::read(&result.outputs[0].output_path).unwrap()
    };
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let bytes = import_from(first.path());
    assert_eq!(bytes, import_from(&second.path().join("another/checkout")));

    let (_, document) = UINodeDocument::from_node_bytes(&bytes).unwrap();
    assert_eq!(document.source_document, "project://assets/main.html");
    let mut names = document
        .nodes
        .iter()
        .map(|node| node.source.document.as_str())
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names, ["project://assets/badge.html", "project://assets/main.html"]);
}

/// A build imports every `.html` under an application's `assets/` as its own
/// entry document, so each shipped document must link every component it uses.
#[test]
fn every_application_ui_document_imports_on_its_own() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let cache = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for application in ["acacia-editor-app", "acacia-launcher-app"] {
        let documents = html_documents(&crates.join(application).join("assets/ui"));
        assert!(!documents.is_empty(), "{application} ships no UI documents");
        for document in documents {
            let context = make_ctx(cache.path(), &document);
            if let Err(error) = UIDocumentImporter.execute(&context, &mut ()) {
                failures.push(format!("{}: {error}", document.display()));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "application UI documents fail to import on their own:\n{}",
        failures.join("\n")
    );
}

/// Every `.html` file below `directory`, in path order.
fn html_documents(directory: &Path) -> Vec<std::path::PathBuf> {
    let entries = fs::read_dir(directory).unwrap_or_else(|error| panic!("read {}: {error}", directory.display()));
    let mut documents = Vec::new();
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            documents.extend(html_documents(&path));
        } else if path.extension().is_some_and(|extension| extension == "html") {
            documents.push(path);
        }
    }
    documents.sort();
    documents
}
