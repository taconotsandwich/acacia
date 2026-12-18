use super::{MARKUP, RICH, outline};
use crate::ui_document::{UIDocumentError, add_missing_authoring_ids, check, edit_ui_element_field, ui_source};

#[test]
fn reads_the_authored_outline() {
    let rows = outline(MARKUP);

    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].id, "panel");
    assert_eq!(rows[0].label, "div.root");
    assert_eq!(rows[0].html_id, "panel");
    assert_eq!(rows[2].text, "Start");
    assert!(rows[0].has_children);
}

/// An element the author never named still appears — the outline shows what
/// was written — but it carries no identity until one is stamped, because
/// every edit names its target by that identity.
#[test]
fn shows_elements_without_an_authoring_identity() {
    let rows = outline(r#"<!DOCTYPE html><html><body><label>Missing</label></body></html>"#);

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tag, "label");
    assert!(rows[0].id.is_empty());
}

#[test]
fn keeps_mixed_content_around_an_edited_child() {
    let markup = r#"<!DOCTYPE html>
<html><body><div acacia-id="mixed">before<span acacia-id="inner">middle</span>after</div></body></html>"#;

    let edited = edit_ui_element_field(None, markup, "inner", "text", "MIDDLE").unwrap();

    assert_eq!(edited, markup.replace(">middle<", ">MIDDLE<"));
    let source = ui_source(&edited);
    let mixed = crate::ui_document::element_with_local_id(&source, "mixed").expect("mixed element");
    assert_eq!(source.direct_text(mixed).as_deref(), Some("beforeafter"));
}

#[test]
fn prepares_imported_html_with_explicit_authoring_ids() {
    let markup = r#"<!doctype html>
<html>
<head>
<style>
  #title-screen { background-image: url("project://assets/ui/chrome/title-background.png"); }
</style>
</head>
<body>
  <div id="title-screen">
    <div id="play-button" class="button">PLAY</div>
    <span>Ready</span>
    <div id="play-button"></div>
  </div>
</body>
</html>"#;

    let (prepared, count) = add_missing_authoring_ids(None, markup).unwrap();

    assert_eq!(count, 4);
    assert!(prepared.starts_with("<!doctype html>"));
    assert!(prepared.contains("url(\"project://assets/ui/chrome/title-background.png\")"));
    assert!(prepared.contains("id=\"title-screen\" acacia-id=\"title-screen\""));
    assert!(prepared.contains("id=\"play-button\" class=\"button\" acacia-id=\"play-button\""));
    assert!(prepared.contains("<span acacia-id=\"span\">Ready</span>"));
    assert!(prepared.contains("id=\"play-button\" acacia-id=\"play-button-2\""));

    let rows = outline(&prepared);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].id, "title-screen");
    assert_eq!(rows[1].id, "play-button");
    assert_eq!(rows[2].id, "span");
    assert_eq!(rows[3].id, "play-button-2");
}

/// An `id` the identity grammar would refuse never becomes an identity: the
/// compiler states the grammar and the stamp is shaped to it.
#[test]
fn stamps_an_identity_the_compiler_accepts() {
    let markup = r#"<!DOCTYPE html><html><body><div id="2 fast"></div></body></html>"#;

    let (prepared, count) = add_missing_authoring_ids(None, markup).unwrap();

    assert_eq!(count, 1);
    assert!(prepared.contains("acacia-id=\"element-2-fast\""));
}

#[test]
fn prepare_keeps_valid_documents_unchanged() {
    let (prepared, count) = add_missing_authoring_ids(None, MARKUP).unwrap();

    assert_eq!(count, 0);
    assert_eq!(prepared, MARKUP);
}

/// The editor authors against the manifest the importer compiles against, so
/// an element no selected package declares is refused here rather than at
/// import time.
#[test]
fn refuses_an_element_no_package_declares() {
    let error = check(
        None,
        r#"<!DOCTYPE html><html><body><ui acacia-id="root"></ui></body></html>"#,
    )
    .unwrap_err();

    assert!(
        matches!(
            error,
            UIDocumentError::Compile(ref errors)
                if errors.errors().iter().any(|err| err.kind
                    == acacia_ui_compiler::UICompileErrorKind::UnknownElement {
                        tag: "ui".to_string(),
                    })
        ),
        "unexpected diagnostic: {error}"
    );
}

/// Compile diagnostics reach the editor with the author's line on them.
#[test]
fn reports_a_duplicate_identity_against_the_authored_line() {
    let markup = "<!DOCTYPE html>\
    <html>\n<body>\n<div acacia-id=\"twice\"></div>\n<div acacia-id=\"twice\"></div>\n</body>\n</html>\n";

    let error = check(None, markup).unwrap_err();

    assert!(
        matches!(
            error,
            UIDocumentError::Compile(ref errors)
                if errors.errors().iter().any(|err| err.line() == 4
                    && err.kind
                        == acacia_ui_compiler::UICompileErrorKind::DuplicateLocalId {
                            value: "twice".to_string(),
                        })
        ),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn edits_text_in_place() {
    let edited = edit_ui_element_field(None, MARKUP, "start", "text", "Play").unwrap();

    assert!(edited.contains(">Play</button>"));
    assert_eq!(edited.replace(">Play<", ">Start<"), MARKUP);
}

#[test]
fn edits_classes_and_keeps_the_outline() {
    let edited = edit_ui_element_field(None, MARKUP, "start", "class", "primary wide").unwrap();

    assert_eq!(outline(&edited)[2].classes, "primary wide");
}

#[test]
fn edits_explicit_attributes_without_id_aliases() {
    let edited = edit_ui_element_field(None, MARKUP, "start", "attr:aria-label", "Begin").unwrap();
    assert!(edited.contains("aria-label=\"Begin\""));

    let readonly_id = edit_ui_element_field(None, MARKUP, "start", "attr:acacia-id", "other").unwrap_err();
    assert!(matches!(
        readonly_id,
        UIDocumentError::UnsupportedField(ref field) if field == "attr:acacia-id"
    ));

    let invalid_name = edit_ui_element_field(None, MARKUP, "start", "attr:aria label", "Begin").unwrap_err();
    assert!(matches!(
        invalid_name,
        UIDocumentError::UnsupportedField(ref field) if field == "attr:aria label"
    ));
}

#[test]
fn element_field_edit_touches_only_the_target_span() {
    let edited = edit_ui_element_field(None, RICH, "start", "text", "Play").unwrap();

    // Doctype, comment, and the inline style block (with its comment) survive.
    assert!(edited.starts_with("<!doctype html>\n<!-- hand authored hud -->\n"));
    assert!(edited.contains("#panel { width: 240px; }"));
    assert!(edited.contains("/* keep me verbatim */"));
    // The only change is the button text; reversing it recovers the original.
    assert!(edited.contains(">Play</button>"));
    assert_eq!(edited.replace(">Play<", ">Start<"), RICH);
}

#[test]
fn attribute_edit_leaves_the_rest_byte_identical() {
    let edited = edit_ui_element_field(None, RICH, "start", "class", "primary wide").unwrap();

    assert_eq!(edited.replace("\"primary wide\"", "\"primary\""), RICH);
}

#[test]
fn splice_failure_reports_missing_element() {
    let err = edit_ui_element_field(None, RICH, "ghost", "text", "x").unwrap_err();

    assert!(matches!(err, UIDocumentError::MissingElement(id) if id == "ghost"));
}
