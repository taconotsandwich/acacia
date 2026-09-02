use acacia_ui_style::CssDropReason;

use super::{parse_ui_document, parse_ui_document_with_diagnostics};

#[test]
fn parses_new_document_template_into_panel_with_controls() {
    // The same template the editor's "New UI Document" writes; it must parse
    // into a real DOM with the authored controls.
    let markup = "<html>\n  <body>\n    <panel class=\"root\">\n      <label text=\"New Document\"></label>\n      <button text=\"Click\"></button>\n    </panel>\n  </body>\n</html>\n";
    let document = parse_ui_document(markup);
    assert!(document.dom.nodes.iter().any(|node| node.tag == "panel"));
    assert!(document.dom.nodes.iter().any(|node| node.tag == "label"));
    assert!(document.dom.nodes.iter().any(|node| node.tag == "button"));
}

#[test]
fn parses_runtime_document_from_body_subtree() {
    let markup = concat!(
        "<!doctype html><html><head>",
        "<style>.panel { width: 100px; }</style>",
        "<link rel=\"stylesheet\" href=\"theme.css\">",
        "</head><body id=\"root\"><div id=\"main\">Play</div></body></html>"
    );
    let document = parse_ui_document(markup);

    assert_eq!(document.dom.root, 0);
    assert_eq!(document.dom.node(0).tag, "body");
    assert_eq!(document.dom.node(0).id.as_deref(), Some("root"));
    assert!(document.dom.query_selector("#main").is_some());
    assert!(document
        .dom
        .nodes
        .iter()
        .all(|node| node.tag != "head" && node.tag != "style" && node.tag != "link"));
    assert_eq!(document.stylesheets.len(), 1);
    assert_eq!(document.css_hrefs, vec!["theme.css".to_string()]);
}

#[test]
fn inline_style_drops_are_surfaced_as_diagnostics() {
    // An inline `<style>` block with one good and one unknown property: the
    // good declaration still applies (zero behavior change) and the dropped
    // one is reported so the author knows why it did nothing.
    let markup = concat!(
        "<html><head><style>",
        ".panel { width: 100px; wiggle: 3px; }",
        "</style></head><body><div id=\"main\"></div></body></html>"
    );
    let (document, diagnostics) = parse_ui_document_with_diagnostics(markup);
    assert_eq!(document.stylesheets.len(), 1);
    assert_eq!(document.stylesheets[0].rules[0].declarations.len(), 1);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diagnostics[0].property.as_deref(), Some("wiggle"));
}

#[test]
fn valid_inline_style_yields_no_diagnostics() {
    let markup = "<html><head><style>.panel { width: 100px; }</style></head><body></body></html>";
    let (document, diagnostics) = parse_ui_document_with_diagnostics(markup);
    assert_eq!(document.stylesheets.len(), 1);
    assert!(
        diagnostics.is_empty(),
        "valid inline CSS must not produce diagnostics, got {diagnostics:?}"
    );
}
