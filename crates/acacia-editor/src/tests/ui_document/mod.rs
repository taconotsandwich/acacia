use super::{
    add_missing_authoring_ids, css_selector_for_element, edit_stylesheet_field,
    edit_ui_element_field, embedded_style_blocks, insert_ui_element_template,
    insert_ui_element_template_with_registry, linked_stylesheet_hrefs, outline_rows,
    parse_ui_document, render_ui_element, resolve_element_style_properties,
    set_stylesheet_property, stylesheet_rules, UiDocumentContent, UiElementTemplateDescriptor,
    UiElementTemplateRegistry, UiStyleSourceKind, UiStylesheetSource,
};
use acacia_ui_style::{parse_stylesheet, BoxSizing, CssProperty, LengthPercentageAuto};

const MARKUP: &str = r#"<html>
  <head>
    <style>
      #panel { width: 240px; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="panel" id="panel" class="root">
      <label data-acacia-id="title">Title</label>
      <button data-acacia-id="start" class="primary">Start</button>
    </panel>
  </body>
</html>
"#;

#[test]
fn parses_stable_ui_outline() {
    let root = parse_ui_document(MARKUP).unwrap();
    let rows = outline_rows(&root);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].id, "panel");
    assert_eq!(rows[0].label, "panel.root");
    assert_eq!(rows[2].text, "Start");
}

#[test]
fn parser_and_serializer_preserve_mixed_content_order() {
    let root = parse_ui_document(
        r#"<html><body><div data-acacia-id="mixed">before<span data-acacia-id="inner">middle</span>after</div></body></html>"#,
    )
    .unwrap();
    let body = root
        .element_children()
        .find(|element| element.tag == "body")
        .expect("body");
    let mixed = body.element_children().next().expect("mixed element");

    assert!(matches!(
        mixed.content.as_slice(),
        [
            UiDocumentContent::Text(before),
            UiDocumentContent::Element(inner),
            UiDocumentContent::Text(after),
        ] if before == "before"
            && inner.id == "inner"
            && inner.direct_text_content() == "middle"
            && after == "after"
    ));

    let serialized = render_ui_element(&root);
    assert!(serialized.contains(
        r#"<div data-acacia-id="mixed">before<span data-acacia-id="inner">middle</span>after</div>"#,
    ));
}

#[test]
fn rejects_elements_without_stable_ids() {
    let err = parse_ui_document("<html><body><label>Missing</label></body></html>").unwrap_err();
    assert!(err.to_string().contains("data-acacia-id"));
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

    let (prepared, count) = add_missing_authoring_ids(markup).unwrap();

    assert_eq!(count, 4);
    assert!(prepared.starts_with("<!doctype html>"));
    assert!(prepared.contains("url(\"project://assets/ui/chrome/title-background.png\")"));
    assert!(prepared.contains("id=\"title-screen\" data-acacia-id=\"title-screen\""));
    assert!(prepared.contains("id=\"play-button\" class=\"button\" data-acacia-id=\"play-button\""));
    assert!(prepared.contains("<span data-acacia-id=\"span\">Ready</span>"));
    assert!(prepared.contains("id=\"play-button\" data-acacia-id=\"play-button-2\""));

    let rows = outline_rows(&parse_ui_document(&prepared).unwrap());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].id, "title-screen");
    assert_eq!(rows[1].id, "play-button");
    assert_eq!(rows[2].id, "span");
    assert_eq!(rows[3].id, "play-button-2");
}

#[test]
fn prepare_keeps_valid_documents_unchanged() {
    let (prepared, count) = add_missing_authoring_ids(MARKUP).unwrap();

    assert_eq!(count, 0);
    assert_eq!(prepared, MARKUP);
}

#[test]
fn rejects_non_html_roots() {
    let old_root = "ui";
    let markup = format!("<{old_root} data-acacia-id=\"root\"></{old_root}>");
    let err = parse_ui_document(&markup).unwrap_err();
    assert!(err.to_string().contains("root must be <html>"));
}

#[test]
fn edits_text_and_serializes_markup() {
    let edited = edit_ui_element_field(MARKUP, "start", "text", "Play").unwrap();
    assert!(edited.contains(">Play</button>"));
    assert!(edited.contains("data-acacia-id=\"start\""));
    assert!(edited.contains("<html>"));
    assert!(edited.contains("<body>"));
}

#[test]
fn edits_classes_and_preserves_tree() {
    let edited = edit_ui_element_field(MARKUP, "start", "class", "primary wide").unwrap();
    let root = parse_ui_document(&edited).unwrap();
    let rows = outline_rows(&root);
    assert_eq!(rows[2].classes, "primary wide");
}

#[test]
fn edits_explicit_attributes_without_id_aliases() {
    let edited = edit_ui_element_field(MARKUP, "start", "attr:aria-label", "Begin").unwrap();
    assert!(edited.contains("aria-label=\"Begin\""));

    let readonly_id = edit_ui_element_field(MARKUP, "start", "attr:data-acacia-id", "other")
        .unwrap_err()
        .to_string();
    assert!(readonly_id.contains("unsupported"));

    let invalid_name = edit_ui_element_field(MARKUP, "start", "attr:aria label", "Begin")
        .unwrap_err()
        .to_string();
    assert!(invalid_name.contains("unsupported"));
}

/// A hand-authored document carrying the fidelity-sensitive constructs a
/// regenerating serializer would destroy: a doctype, a leading comment, and
/// an inline `<style>` block with its own comment.
const RICH: &str = "<!doctype html>\n<!-- hand authored hud -->\n<html>\n  <head>\n    <style>\n      #panel { width: 240px; }\n      /* keep me verbatim */\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel\" id=\"panel\" class=\"root\">\n      <label data-acacia-id=\"title\">Title</label>\n      <button data-acacia-id=\"start\" class=\"primary\">Start</button>\n    </panel>\n  </body>\n</html>\n";

#[test]
fn element_field_edit_touches_only_the_target_span() {
    let edited = edit_ui_element_field(RICH, "start", "text", "Play").unwrap();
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
    let edited = edit_ui_element_field(RICH, "start", "class", "primary wide").unwrap();
    assert_eq!(edited.replace("\"primary wide\"", "\"primary\""), RICH);
}

#[test]
fn template_insert_preserves_prolog_comment_and_existing_style() {
    let (edited, inserted_id) = insert_ui_element_template(RICH, "panel", "button").unwrap();

    assert_eq!(inserted_id, "button");
    // Fidelity-sensitive constructs are untouched.
    assert!(edited.starts_with("<!doctype html>\n<!-- hand authored hud -->\n"));
    assert!(edited.contains("      #panel { width: 240px; }\n"));
    assert!(edited.contains("/* keep me verbatim */"));
    // The existing element bytes are preserved verbatim.
    assert!(edited.contains("<button data-acacia-id=\"start\" class=\"primary\">Start</button>"));
    // The new element and its authoring CSS are added.
    assert!(edited.contains("data-acacia-id=\"button\""));
    assert!(edited.contains(".acacia-ui-button"));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn splice_failure_reports_missing_element() {
    let err = edit_ui_element_field(RICH, "ghost", "text", "x").unwrap_err();
    assert!(matches!(err, super::UiDocumentError::MissingElement(id) if id == "ghost"));
}

#[test]
fn serializes_empty_elements_with_explicit_end_tags() {
    let root =
        parse_ui_document(r#"<html><body><label data-acacia-id="label"/></body></html>"#).unwrap();
    assert!(render_ui_element(&root).contains("<label data-acacia-id=\"label\"></label>"));
}

#[test]
fn inserts_button_template_with_explicit_id_and_css() {
    let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", "button").unwrap();

    assert_eq!(inserted_id, "button");
    assert!(edited.contains("data-acacia-id=\"button\""));
    assert!(edited.contains("class=\"acacia-ui-button\""));
    assert!(edited.contains(".acacia-ui-button"));
    assert!(edited.contains("    <style>\n      #panel { width: 240px; }\n"));

    let rows = outline_rows(&parse_ui_document(&edited).unwrap());
    let inserted = rows
        .iter()
        .find(|row| row.id == "button")
        .expect("inserted button row");
    assert_eq!(inserted.depth, 1);
    assert_eq!(inserted.text, "Button");
}

#[test]
fn inserts_image_template_with_background_image_css() {
    let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", "image").unwrap();

    assert_eq!(inserted_id, "image");
    assert!(edited.contains("data-acacia-id=\"image\""));
    assert!(edited.contains("class=\"acacia-ui-image\""));
    assert!(edited.contains(".acacia-ui-image"));
    assert!(edited.contains("background-size: contain"));

    let rows = outline_rows(&parse_ui_document(&edited).unwrap());
    let inserted = rows
        .iter()
        .find(|row| row.id == "image")
        .expect("inserted image row");
    assert_eq!(inserted.tag, "div");
    assert_eq!(inserted.label, "div.acacia-ui-image");

    let diagnostics: Vec<_> = embedded_style_blocks(&edited)
        .into_iter()
        .flat_map(|block| acacia_ui_style::parse_stylesheet_with_diagnostics(&block.css).1)
        .collect();
    assert!(
        diagnostics.is_empty(),
        "built-in image template emitted unsupported runtime CSS: {diagnostics:?}"
    );
}

#[test]
fn extracts_linked_stylesheet_hrefs_from_html() {
    let hrefs = linked_stylesheet_hrefs(
        r#"<html><head>
              <link rel="stylesheet" href="theme.css" />
              <link rel="icon" href="ignored.png" />
              <link REL="stylesheet" HREF="layout.css" />
            </head><body></body></html>"#,
    )
    .unwrap();

    assert_eq!(hrefs, vec!["theme.css", "layout.css"]);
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
fn resolves_selected_element_style_properties_by_specificity_and_order() {
    let root = parse_ui_document(
        r#"<html><body>
              <div id="hud" class="panel" data-acacia-id="hud">
                <button id="start" class="button primary" data-acacia-id="start">Play</button>
              </div>
            </body></html>"#,
    )
    .unwrap();
    let css = r#"
          button { width: 80px; color: white; }
          .panel .button { width: 96px; }
          #start { width: 128px; }
        "#;
    let source = UiStylesheetSource {
        kind: UiStyleSourceKind::EmbeddedStyle,
        key: "style:0",
        css,
    };

    let resolved = resolve_element_style_properties(&root, "start", &[source]).unwrap();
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
    assert_eq!(css_selector_for_element(&root, "start").unwrap(), "#start");
}

#[test]
fn resolves_with_runtime_attribute_sibling_and_structural_selectors() {
    let root = parse_ui_document(
        r#"<html><body>
              <div id="lead" data-acacia-id="lead"></div>
              <button id="target" data-acacia-id="target" data-role="primary-action" disabled="true">Play</button>
            </body></html>"#,
    )
    .unwrap();
    let css = r#"
          [data-role] { width: 40px; }
          [data-role^="primary"] { width: 50px; }
          #lead + button:last-child[data-role$="action"]:disabled { width: 60px; }
          #lead ~ button { color: red; }
          button:hover { height: 99px; }
          button:unsupported { width: 999px; }
        "#;
    let source = UiStylesheetSource {
        kind: UiStyleSourceKind::EmbeddedStyle,
        key: "style:0",
        css,
    };

    let resolved = resolve_element_style_properties(&root, "target", &[source]).unwrap();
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

#[test]
fn inserts_video_template_with_tag_class_and_css() {
    let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", "video").unwrap();

    assert_eq!(inserted_id, "video");
    assert!(edited.contains("data-acacia-id=\"video\""));
    // The runtime `<video>` element tag and its authoring class/CSS.
    assert!(edited.contains("<video"));
    assert!(edited.contains("class=\"acacia-ui-video\""));
    assert!(edited.contains(".acacia-ui-video"));

    // The document round-trips and the element shows up in the outline.
    let rows = outline_rows(&parse_ui_document(&edited).unwrap());
    let inserted = rows
        .iter()
        .find(|row| row.id == "video")
        .expect("inserted video row");
    assert_eq!(inserted.depth, 1);

    // A `src` can then be set through the standard attribute-edit path the
    // inspector uses, producing the runtime-resolvable `<video src=...>`.
    let with_src = edit_ui_element_field(&edited, "video", "attr:src", "clips/intro.gif").unwrap();
    assert!(with_src.contains("src=\"clips/intro.gif\""));
}

#[test]
fn inserts_body_level_template_when_parent_is_empty() {
    let (edited, inserted_id) = insert_ui_element_template(MARKUP, "", "panel").unwrap();

    assert_eq!(inserted_id, "panel-2");
    let rows = outline_rows(&parse_ui_document(&edited).unwrap());
    let inserted = rows
        .iter()
        .find(|row| row.id == "panel-2")
        .expect("inserted panel row");
    assert_eq!(inserted.depth, 0);
}

#[test]
fn inserts_control_templates_with_runtime_tags_and_css() {
    // The three controls added for the full insertion vocabulary use the
    // element tags the runtime recognizes (`input`/`toggle`/`slider`), a
    // stable authoring id, and their own authoring CSS rule.
    for (key, tag, class) in [
        ("input", "input", "acacia-ui-input"),
        ("toggle", "toggle", "acacia-ui-toggle"),
        ("slider", "slider", "acacia-ui-slider"),
    ] {
        let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", key).unwrap();

        assert_eq!(inserted_id, key);
        assert!(edited.contains(&format!("data-acacia-id=\"{key}\"")));
        assert!(edited.contains(&format!("<{tag}")));
        assert!(edited.contains(&format!("class=\"{class}\"")));
        assert!(edited.contains(&format!(".{class}")));

        // The document round-trips and the control shows up in the outline
        // under its parent.
        let rows = outline_rows(&parse_ui_document(&edited).unwrap());
        let inserted = rows
            .iter()
            .find(|row| row.id == key)
            .expect("inserted control row");
        assert_eq!(inserted.depth, 1);
    }
}

#[test]
fn inserts_every_valid_html_or_custom_element_as_a_generic_template() {
    for tag in ["section", "article", "nav", "details", "custom-widget"] {
        let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", tag).unwrap();
        assert_eq!(inserted_id, tag);
        assert!(edited.contains(&format!("<{tag} data-acacia-id=\"{tag}\" id=\"{tag}\"")));
        let rows = outline_rows(&parse_ui_document(&edited).unwrap());
        let inserted = rows
            .iter()
            .find(|row| row.id == tag)
            .expect("generic element appears in the authoring outline");
        assert_eq!(inserted.tag, tag);
        assert!(inserted.classes.is_empty());
    }
}

#[test]
fn package_descriptor_registry_supplies_defaults_without_new_dom_types() {
    let mut registry = UiElementTemplateRegistry::with_builtins();
    registry
        .register(
            UiElementTemplateDescriptor::new("shader-preview", "figure")
                .unwrap()
                .with_class("shader-preview")
                .with_text("Preview")
                .with_css(".shader-preview { width: 180px; height: 96px; }"),
        )
        .unwrap();
    let (edited, inserted_id) =
        insert_ui_element_template_with_registry(MARKUP, "panel", "shader-preview", &registry)
            .unwrap();

    assert_eq!(inserted_id, "shader-preview");
    assert!(edited.contains("<figure data-acacia-id=\"shader-preview\""));
    assert!(edited.contains("class=\"shader-preview\""));
    assert!(edited.contains(">Preview</figure>"));
    assert!(edited.contains(".shader-preview { width: 180px; height: 96px; }"));
}

#[test]
fn rejects_invalid_generic_tag_names_and_descriptor_conflicts() {
    let error = insert_ui_element_template(MARKUP, "panel", "bad tag")
        .unwrap_err()
        .to_string();
    assert!(error.contains("name 'bad tag' is invalid"));

    let mut registry = UiElementTemplateRegistry::with_builtins();
    let error = registry
        .register(UiElementTemplateDescriptor::new("button", "button").unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("already registered"));
}

#[test]
fn chrome_that_declares_padding_or_a_border_measures_the_border_box() {
    // The engine's `box-sizing` initial is CSS's `content-box`, so a chrome rule
    // that declares a size next to padding or a border would draw wider and
    // taller than the numbers it states. Each such rule says `border-box` so the
    // authored size is the size the chrome occupies; the check is derived from
    // the parsed declarations rather than a list, so a new template with padding
    // cannot quietly skip it.
    for template in UiElementTemplateRegistry::with_builtins().descriptors() {
        let sheet = parse_stylesheet(template.css()).expect("builtin chrome CSS parses");
        for rule in &sheet.rules {
            let spaced = rule.declarations.iter().any(|declaration| {
                matches!(
                    declaration.property,
                    CssProperty::PaddingTop(..)
                        | CssProperty::PaddingRight(..)
                        | CssProperty::PaddingBottom(..)
                        | CssProperty::PaddingLeft(..)
                        | CssProperty::BorderTopWidth(..)
                        | CssProperty::BorderRightWidth(..)
                        | CssProperty::BorderBottomWidth(..)
                        | CssProperty::BorderLeftWidth(..)
                )
            });
            let border_box = rule.declarations.iter().any(|declaration| {
                declaration.property == CssProperty::BoxSizing(BoxSizing::BorderBox)
            });
            assert_eq!(
                spaced,
                border_box,
                "`{}` chrome declares padding or a border ({spaced}) and border-box ({border_box}); \
                 the two must agree so its authored size is the size it draws",
                template.key()
            );
        }
    }
}

#[test]
fn the_sized_chrome_keeps_the_extent_its_rule_states() {
    // The templates that pair a declared extent with padding or a border. Under
    // `content-box` each would draw its padding and border on top of the number
    // below, so pinning the parsed extents catches the other way a chrome rule
    // could drift: inflating its numbers instead of naming the box it measures.
    let px = LengthPercentageAuto::Px;
    for (key, extent) in [
        ("button", CssProperty::MinWidth(px(96.0))),
        ("button", CssProperty::MinHeight(px(32.0))),
        ("input", CssProperty::MinWidth(px(160.0))),
        ("input", CssProperty::MinHeight(px(28.0))),
        ("toggle", CssProperty::Width(px(20.0))),
        ("toggle", CssProperty::Height(px(20.0))),
        ("video", CssProperty::Width(px(320.0))),
        ("video", CssProperty::Height(px(180.0))),
    ] {
        let registry = UiElementTemplateRegistry::with_builtins();
        let css = registry.get(key).expect("builtin chrome template").css();
        let sheet = parse_stylesheet(css).expect("builtin chrome CSS parses");
        assert!(
            sheet.rules[0]
                .declarations
                .iter()
                .any(|declaration| declaration.property == extent),
            "`{key}` must still occupy the extent its rule states: {extent:?}"
        );
    }
}
