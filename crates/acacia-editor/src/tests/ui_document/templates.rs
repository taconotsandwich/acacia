use acacia_ui_style::{parse_stylesheet, BoxSizing, CssProperty, LengthPercentageAuto};

use super::{outline, MARKUP, RICH};
use crate::ui_document::{
    check, edit_ui_element_field, embedded_style_blocks, insert_ui_element_template,
    insert_ui_element_template_with_registry, UiElementTemplateDescriptor,
    UiElementTemplateRegistry,
};

#[test]
fn template_insert_preserves_prolog_comment_and_existing_style() {
    let (edited, inserted_id) = insert_ui_element_template(None, RICH, "panel", "button").unwrap();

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
    check(None, &edited).unwrap();
}

#[test]
fn inserts_button_template_with_explicit_id_and_css() {
    let (edited, inserted_id) =
        insert_ui_element_template(None, MARKUP, "panel", "button").unwrap();

    assert_eq!(inserted_id, "button");
    assert!(edited.contains("data-acacia-id=\"button\""));
    assert!(edited.contains("class=\"acacia-ui-button\""));
    assert!(edited.contains(".acacia-ui-button"));
    assert!(edited.contains("    <style>\n      #panel { width: 240px; }\n"));

    let rows = outline(&edited);
    let inserted = rows
        .iter()
        .find(|row| row.id == "button")
        .expect("inserted button row");
    assert_eq!(inserted.depth, 1);
    assert_eq!(inserted.text, "Button");
}

#[test]
fn inserts_image_template_with_background_image_css() {
    let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "panel", "image").unwrap();

    assert_eq!(inserted_id, "image");
    assert!(edited.contains("data-acacia-id=\"image\""));
    assert!(edited.contains("class=\"acacia-ui-image\""));
    assert!(edited.contains(".acacia-ui-image"));
    assert!(edited.contains("background-size: contain"));

    let rows = outline(&edited);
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
fn inserts_video_template_with_tag_class_and_css() {
    let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "panel", "video").unwrap();

    assert_eq!(inserted_id, "video");
    // The runtime `<video>` element tag and its authoring class/CSS.
    assert!(edited.contains("data-acacia-id=\"video\""));
    assert!(edited.contains("<video"));
    assert!(edited.contains("class=\"acacia-ui-video\""));
    assert!(edited.contains(".acacia-ui-video"));

    let inserted = outline(&edited)
        .into_iter()
        .find(|row| row.id == "video")
        .expect("inserted video row");
    assert_eq!(inserted.depth, 1);

    // A `src` can then be set through the standard attribute-edit path the
    // inspector uses, producing the runtime-resolvable `<video src=...>`.
    let with_src =
        edit_ui_element_field(None, &edited, "video", "attr:src", "clips/intro.gif").unwrap();
    assert!(with_src.contains("src=\"clips/intro.gif\""));
}

#[test]
fn inserts_body_level_template_when_parent_is_empty() {
    let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "", "panel").unwrap();

    assert_eq!(inserted_id, "panel-2");
    let inserted = outline(&edited)
        .into_iter()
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
        let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "panel", key).unwrap();

        assert_eq!(inserted_id, key);
        assert!(edited.contains(&format!("data-acacia-id=\"{key}\"")));
        assert!(edited.contains(&format!("<{tag}")));
        assert!(edited.contains(&format!("class=\"{class}\"")));
        assert!(edited.contains(&format!(".{class}")));

        // The control shows up in the outline under its parent.
        let inserted = outline(&edited)
            .into_iter()
            .find(|row| row.id == key)
            .expect("inserted control row");
        assert_eq!(inserted.depth, 1);
    }
}

/// Any element the manifest declares can be inserted, descriptor or not: the
/// registry supplies chrome, it does not decide what exists.
#[test]
fn inserts_every_declared_element_as_a_generic_template() {
    for tag in ["section", "article", "nav", "aside", "footer"] {
        let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "panel", tag).unwrap();

        assert_eq!(inserted_id, tag);
        assert!(edited.contains(&format!("<{tag} data-acacia-id=\"{tag}\" id=\"{tag}\"")));
        let inserted = outline(&edited)
            .into_iter()
            .find(|row| row.id == tag)
            .expect("generic element appears in the authoring outline");
        assert_eq!(inserted.tag, tag);
        assert!(inserted.classes.is_empty());
    }
}

/// Insertion is checked against the same manifest the importer compiles
/// against, so an element no package declares never reaches the file — not
/// even through a registered descriptor.
#[test]
fn refuses_a_template_no_package_declares() {
    let error = insert_ui_element_template(None, MARKUP, "panel", "custom-widget")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("no selected package declares the element <custom-widget>"),
        "unexpected diagnostic: {error}"
    );

    let mut registry = UiElementTemplateRegistry::with_builtins();
    registry
        .register(
            UiElementTemplateDescriptor::new("shader-preview", "figure")
                .unwrap()
                .with_class("shader-preview"),
        )
        .unwrap();
    let error = insert_ui_element_template_with_registry(
        None,
        MARKUP,
        "panel",
        "shader-preview",
        &registry,
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("no selected package declares the element <figure>"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn package_descriptor_registry_supplies_defaults_without_new_dom_types() {
    let mut registry = UiElementTemplateRegistry::with_builtins();
    registry
        .register(
            UiElementTemplateDescriptor::new("shader-preview", "section")
                .unwrap()
                .with_class("shader-preview")
                .with_text("Preview")
                .with_css(".shader-preview { width: 180px; height: 96px; }"),
        )
        .unwrap();
    let (edited, inserted_id) = insert_ui_element_template_with_registry(
        None,
        MARKUP,
        "panel",
        "shader-preview",
        &registry,
    )
    .unwrap();

    assert_eq!(inserted_id, "shader-preview");
    assert!(edited.contains("<section data-acacia-id=\"shader-preview\""));
    assert!(edited.contains("class=\"shader-preview\""));
    assert!(edited.contains(">Preview</section>"));
    assert!(edited.contains(".shader-preview { width: 180px; height: 96px; }"));
}

#[test]
fn rejects_invalid_generic_tag_names_and_descriptor_conflicts() {
    let error = insert_ui_element_template(None, MARKUP, "panel", "bad tag")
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
                    declaration.parsed(),
                    Some(
                        CssProperty::PaddingTop(..)
                            | CssProperty::PaddingRight(..)
                            | CssProperty::PaddingBottom(..)
                            | CssProperty::PaddingLeft(..)
                            | CssProperty::BorderTopWidth(..)
                            | CssProperty::BorderRightWidth(..)
                            | CssProperty::BorderBottomWidth(..)
                            | CssProperty::BorderLeftWidth(..)
                    )
                )
            });
            let border_box = rule.declarations.iter().any(|declaration| {
                declaration.parsed() == Some(&CssProperty::BoxSizing(BoxSizing::BorderBox))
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
                .any(|declaration| declaration.parsed() == Some(&extent)),
            "`{key}` must still occupy the extent its rule states: {extent:?}"
        );
    }
}
