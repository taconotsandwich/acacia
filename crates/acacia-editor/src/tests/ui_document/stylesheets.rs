use acacia_ui_style::parse_stylesheet;

use super::MARKUP;
use crate::ui_document::{
    css_selector_for_element, edit_stylesheet_field, embedded_style_blocks,
    insert_embedded_style_block, resolve_element_style_properties, set_inline_style_property,
    set_stylesheet_property, stylesheet_rules, ui_source, UiStyleSourceKind, UiStylesheetSource,
};

#[test]
fn reads_linked_stylesheet_hrefs() {
    let source = ui_source(
        r#"<html><head>
              <link rel="stylesheet" href="theme.css" />
              <link rel="icon" href="ignored.png" />
              <link REL="stylesheet" HREF="layout.css" />
            </head><body></body></html>"#,
    );

    assert_eq!(source.stylesheet_links(), vec!["theme.css", "layout.css"]);
}

#[test]
fn parses_stylesheet_rules_for_inspector_rows() {
    let css = r#"
/* keep comment */
.panel, #hud {
  color: white;
  background-image: url("atlas:ui;panel");
}

@media screen {
  .ignored { color: red; }
}

.button {
  border-color: #fff !important
}
"#;

    let rules = stylesheet_rules(css);

    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].selector, ".panel, #hud");
    assert_eq!(rules[0].declarations[0].property, "color");
    assert_eq!(rules[0].declarations[0].value, "white");
    assert_eq!(rules[0].declarations[1].property, "background-image");
    assert_eq!(rules[0].declarations[1].value, "url(\"atlas:ui;panel\")");
    assert_eq!(rules[1].selector, ".button");
    assert!(rules[1].declarations[0].important);
}

#[test]
fn edits_stylesheet_selector_and_declaration_value() {
    let css = ".panel {\n  color: white;\n  width: 120px;\n}\n";
    let edited = edit_stylesheet_field(css, "selector:0", ".hud-panel").unwrap();
    assert_eq!(
        edited,
        ".hud-panel {\n  color: white;\n  width: 120px;\n}\n"
    );

    let edited = edit_stylesheet_field(&edited, "decl:0:1", "240px").unwrap();
    assert_eq!(
        edited,
        ".hud-panel {\n  color: white;\n  width: 240px;\n}\n"
    );
}

#[test]
fn extracts_embedded_style_blocks_with_source_ranges() {
    let markup = "<html><head><style>\n#hud { width: 320px; }\n</style></head><body></body></html>";
    let blocks = embedded_style_blocks(markup);

    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].index, 0);
    assert_eq!(blocks[0].css, "\n#hud { width: 320px; }\n");
    assert_eq!(&markup[blocks[0].content_range.clone()], blocks[0].css);
}

#[test]
fn adds_a_style_block_to_a_document_without_one() {
    let markup = "<html>\n<body>\n<div data-acacia-id=\"hud\"></div>\n</body>\n</html>\n";

    let edited = insert_embedded_style_block(markup, "#hud { width: 8px; }\n").unwrap();

    assert!(edited.contains("<head>\n<style>\n#hud { width: 8px; }\n</style>\n</head>\n<body>"));
    assert_eq!(embedded_style_blocks(&edited).len(), 1);
}

#[test]
fn resolves_selected_element_style_properties_by_specificity_and_order() {
    let source = ui_source(
        r#"<html><body>
              <div id="hud" class="panel" data-acacia-id="hud">
                <button id="start" class="button primary" data-acacia-id="start">Play</button>
              </div>
            </body></html>"#,
    );
    let css = r#"
          button { width: 80px; color: white; }
          .panel .button { width: 96px; }
          #start { width: 128px; }
        "#;
    let stylesheet = UiStylesheetSource {
        kind: UiStyleSourceKind::EmbeddedStyle,
        key: "style:0",
        css,
    };

    let resolved = resolve_element_style_properties(&source, "start", &[stylesheet]).unwrap();
    let width = resolved
        .iter()
        .find(|property| property.property == "width")
        .expect("resolved width");
    let color = resolved
        .iter()
        .find(|property| property.property == "color")
        .expect("resolved color");

    assert_eq!(width.value, "128px");
    assert_eq!(width.selector, "#start");
    assert_eq!(width.rule_index, Some(2));
    assert_eq!(width.declaration_index, Some(0));
    assert_eq!(color.value, "white");
    assert_eq!(
        css_selector_for_element(&source, "start").unwrap(),
        "#start"
    );
}

#[test]
fn resolves_with_runtime_attribute_sibling_and_structural_selectors() {
    let source = ui_source(
        r#"<html><body>
              <div id="lead" data-acacia-id="lead"></div>
              <button id="target" data-acacia-id="target" data-role="primary-action" disabled="true">Play</button>
            </body></html>"#,
    );
    let css = r#"
          [data-role] { width: 40px; }
          [data-role^="primary"] { width: 50px; }
          #lead + button:last-child[data-role$="action"]:disabled { width: 60px; }
          #lead ~ button { color: red; }
          button:hover { height: 99px; }
          button:unsupported { width: 999px; }
        "#;
    let stylesheet = UiStylesheetSource {
        kind: UiStyleSourceKind::EmbeddedStyle,
        key: "style:0",
        css,
    };

    let resolved = resolve_element_style_properties(&source, "target", &[stylesheet]).unwrap();
    let width = resolved
        .iter()
        .find(|property| property.property == "width")
        .expect("resolved width");
    let color = resolved
        .iter()
        .find(|property| property.property == "color")
        .expect("resolved color");

    assert_eq!(width.value, "60px");
    assert_eq!(
        width.selector,
        "#lead + button:last-child[data-role$=\"action\"]:disabled"
    );
    assert_eq!(color.value, "red");
    assert!(
        resolved
            .iter()
            .all(|property| property.property != "height"),
        "inactive runtime pseudo-state must not be reported as a match"
    );
}

/// The inline `style` attribute the cascade reads is the one the author wrote,
/// and setting a property rewrites that attribute in place.
#[test]
fn sets_an_inline_style_property_in_place() {
    let markup =
        r#"<html><body><div data-acacia-id="hud" style="color: white;">x</div></body></html>"#;

    let edited = set_inline_style_property(None, markup, "hud", "width", "12px").unwrap();

    assert!(edited.contains("style=\"color: white; width: 12px;\""));
    let source = ui_source(&edited);
    let stylesheet = UiStylesheetSource {
        kind: UiStyleSourceKind::EmbeddedStyle,
        key: "style:0",
        css: "",
    };
    let resolved = resolve_element_style_properties(&source, "hud", &[stylesheet]).unwrap();
    let width = resolved
        .iter()
        .find(|property| property.property == "width")
        .expect("resolved width");
    assert_eq!(width.value, "12px");
    assert_eq!(width.source_kind, UiStyleSourceKind::Inline);
}

#[test]
fn sets_stylesheet_property_by_selector() {
    let css = "#hud {\n  width: 320px;\n}\n";
    let edited = set_stylesheet_property(css, "#hud", "width", "480px").unwrap();
    assert_eq!(edited, "#hud {\n  width: 480px;\n}\n");

    let edited = set_stylesheet_property(&edited, "#hud", "height", "240px").unwrap();
    assert_eq!(edited, "#hud {\n  width: 480px;\n  height: 240px;\n}\n");

    let edited = set_stylesheet_property(&edited, "#panel", "display", "flex").unwrap();
    assert!(edited.contains("#panel {\n  display: flex;\n}\n"));
}

/// The editor writes what the engine implements: the property registry decides
/// which names exist, so a name no longhand or shorthand claims is refused
/// instead of being authored into a document the runtime would drop.
#[test]
fn refuses_a_property_the_style_registry_does_not_define() {
    let css = "#hud {\n  width: 320px;\n}\n";

    // A canonical longhand and a shorthand are both writable.
    assert!(set_stylesheet_property(css, "#hud", "z-index", "3").is_ok());
    assert!(set_stylesheet_property(css, "#hud", "margin", "4px").is_ok());

    for property in ["", "  ", "wiggle", "-width", "float", "Width"] {
        assert!(
            set_stylesheet_property(css, "#hud", property, "1px").is_err(),
            "`{property}` is not a property this engine implements"
        );
    }
}

/// The embedded stylesheet of the shared fixture parses the way the runtime
/// parses it, so an editor row and a mounted document read the same rule.
#[test]
fn embedded_fixture_css_parses_for_the_runtime() {
    let block = embedded_style_blocks(MARKUP).remove(0);

    let sheet = parse_stylesheet(&block.css).expect("fixture CSS parses");

    assert_eq!(sheet.rules.len(), 1);
}
