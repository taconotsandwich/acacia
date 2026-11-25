use super::*;
use acacia_asset::ImportExecuteRequest;
use acacia_core::AssetId;
use acacia_ui_core::CompiledUiDocument;

fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
    acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn temp() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "ui-document-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

/// Import `markup` as `ui.html` and return what the importer produced.
fn import(markup: &str) -> Result<(CompiledUiDocument, String), String> {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("ui.html");
    fs::write(&source, markup).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = UIDocumentImporter
        .execute(&ctx, &mut ())
        .map_err(|err| err.to_string());
    let imported = result.map(|result| {
        let output = &result.outputs[0];
        assert_eq!(output.type_name, "acacia.uicore.compileduidocument");
        let bytes = fs::read(&output.output_path).expect("read cache");
        (
            CompiledUiDocument::from_bytes(&bytes).expect("the import wrote a compiled document"),
            output.type_name.clone(),
        )
    });

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
    imported
}

#[test]
fn writes_the_compiled_document_the_runtime_mounts() {
    let (document, type_name) = import(
        "<html><body><div id=\"root\" data-acacia-id=\"root\" style=\"color: red\">hi</div>\
         <style>.a { width: 8px; }</style></body></html>",
    )
    .expect("the document compiles");

    assert_eq!(type_name, "acacia.uicore.compileduidocument");
    let root = document
        .element_by_local_id("root")
        .expect("the authored identity is resolved at import");
    let element = document
        .element(root)
        .expect("the identity names an element");
    assert_eq!(document.string(element.tag), "div");
    assert_eq!(
        element.dom_id.map(|id| document.string(id)),
        Some("root"),
        "the id attribute is a typed slot, not an attribute string"
    );
    assert_eq!(
        element.inline_style.len(),
        1,
        "the style attribute is parsed at import"
    );
    assert_eq!(document.rules().len(), 1);
    assert_eq!(document.source().line(root), Some(1));
}

#[test]
fn an_undeclared_element_fails_the_import_on_its_authored_line() {
    let error = import("<html><body>\n<div>ok</div>\n<marquee>no</marquee>\n</body></html>")
        .expect_err("no package declares <marquee>");

    assert!(
        error.contains("line 3") && error.contains("marquee"),
        "the diagnostic names the authored line: {error}"
    );
}

#[test]
fn dropped_css_fails_the_import_on_its_authored_line() {
    let error = import("<html><body>\n<style>\n.a { colour: red; }\n</style>\n</body></html>")
        .expect_err("a property the engine does not implement is not silently dropped");

    assert!(
        error.contains("line 3") && error.contains("colour"),
        "the diagnostic names the authored line: {error}"
    );
}

#[test]
fn declares_html_extension() {
    let importer = UIDocumentImporter;
    assert_eq!(importer.metadata().extensions, &["html"]);
}

#[test]
fn the_algorithm_version_follows_the_stored_declarations() {
    let committed = algorithm_version(acacia_ui_core::COMPILED_UI_DECLARATIONS);
    assert_eq!(UIDocumentImporter.metadata().algorithm_version, committed);

    let before = algorithm_version("schema_version 1\ncolor color 1\n");
    let moved = algorithm_version("schema_version 1\ncolor color 2\n");
    assert_ne!(before, moved);
    for key in [&committed, &before, &moved] {
        let digest = key
            .strip_prefix("source-composition-1/declarations-")
            .unwrap_or_else(|| panic!("unexpected algorithm version {key}"));
        assert_eq!(digest.len(), 16, "{key}");
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()), "{key}");
    }
}

#[test]
fn component_sources_are_declared_inputs_and_reimported_into_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("main.html");
    let component = root.join("badge.html");
    fs::write(
        &source,
        "<link rel=ui-component href=badge.html><ui-use component=badge></ui-use>",
    )
    .unwrap();
    let write_component = |text: &str| {
        fs::write(
            &component,
            format!("<ui-component name=badge><span>{text}</span></ui-component>"),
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
        [(key, asset)].into_iter().collect(),
    )
    .unwrap();
    let analysis = UIDocumentImporter.analyze(&request).unwrap();
    assert_eq!(analysis.source_inputs(), std::slice::from_ref(&component));
    analysis.validate_for(&request).unwrap();
    let context = make_ctx(&root.join("cache"), &source);
    let imported_text = || {
        let result = UIDocumentImporter.execute(&context, &mut ()).unwrap();
        let document =
            CompiledUiDocument::from_bytes(&fs::read(&result.outputs[0].output_path).unwrap())
                .unwrap();
        document
            .nodes()
            .iter()
            .filter_map(|node| match node.kind {
                acacia_ui_core::compiled::CompiledNodeKind::Text(text) => {
                    Some(document.string(text).to_owned())
                }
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
            "<link rel=ui-component href=badge.html>\n<ui-use component=badge></ui-use>",
        )
        .unwrap();
        fs::write(
            assets.join("badge.html"),
            "<ui-component name=badge><span>hi</span></ui-component>",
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

    let document = CompiledUiDocument::from_bytes(&bytes).unwrap();
    assert_eq!(
        document.string(document.source().document),
        "project://assets/main.html"
    );
    let mut names = document
        .source()
        .locations
        .iter()
        .map(|location| document.string(location.document))
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    assert_eq!(
        names,
        ["project://assets/badge.html", "project://assets/main.html"]
    );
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
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()));
    let mut documents = Vec::new();
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            documents.extend(html_documents(&path));
        } else if path
            .extension()
            .is_some_and(|extension| extension == "html")
        {
            documents.push(path);
        }
    }
    documents.sort();
    documents
}
