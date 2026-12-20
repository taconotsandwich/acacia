//! Which attributes an element may carry.

use acacia_ui_core::compiled::{CompiledElement, CompiledUIDocument};

use super::{body_children, compile, document, kinds};
use crate::diagnostic::UICompileErrorKind;

/// The first element under the body.
fn first(document: &CompiledUIDocument) -> &CompiledElement {
    document
        .element(body_children(document)[0])
        .expect("the body's first child is an element")
}

fn attribute_names(document: &CompiledUIDocument) -> Vec<&str> {
    first(document)
        .attributes
        .iter()
        .map(|attribute| document.string(attribute.name))
        .collect()
}

#[test]
fn an_attribute_no_selected_package_declares_is_refused() {
    let errors = compile(&document("", r#"<div aria-bogus="Play" titel="x"></div>"#))
        .expect_err("neither attribute is one the engine reads");

    assert_eq!(
        kinds(&errors),
        [
            UICompileErrorKind::UnknownAttribute {
                name: "aria-bogus".into()
            },
            UICompileErrorKind::UnknownAttribute { name: "titel".into() },
        ]
    );
    assert_eq!(errors.errors()[0].kind.rejected_value(), Some("aria-bogus"));
}

#[test]
fn declared_attributes_are_kept_for_the_runtime() {
    let compiled = compile(&document(
        "",
        r#"<div aria-label="Play" popover="auto" acacia-contextmenu="none"></div>"#,
    ))
    .expect("every attribute is declared");

    assert_eq!(
        attribute_names(&compiled),
        ["aria-label", "popover", "acacia-contextmenu"]
    );
}

#[test]
fn author_data_is_kept_for_the_stylesheet() {
    // legacy-rejected-in-test: old data-acacia-id, data-drag, data-drop, data-on, and
    // data-on-stop are plain author data attributes.
    let compiled = compile(&document(
        "",
        concat!(
            r#"<div data-role="primary" "#,
            r#"data-acacia-id="old" data-drag="card" data-drop="slot" "#, // legacy-rejected-in-test
            r#"data-on="click" data-on-stop="click"></div>"#,             // legacy-rejected-in-test
        ),
    ))
    .expect("a data- attribute is the author's");

    assert_eq!(
        attribute_names(&compiled),
        [
            "data-role",
            "data-acacia-id",
            "data-drag",
            "data-drop",
            "data-on",
            "data-on-stop",
        ] // legacy-rejected-in-test
    );
    assert!(compiled.local_ids().is_empty());
}

#[test]
fn a_misspelled_engine_attribute_is_refused() {
    let errors = compile(&document(
        "",
        r#"<div acacia-bind-txt="name" acacia-on-stp="click" acacia-name="x" acacia-bogus="1"></div>"#,
    ))
    .expect_err("each one sits in an engine namespace or fails as an unknown attribute");

    let refused: Vec<_> = kinds(&errors)
        .into_iter()
        .map(|kind| match kind {
            UICompileErrorKind::UnknownAttribute { name } => name,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        refused,
        ["acacia-bind-txt", "acacia-on-stp", "acacia-name", "acacia-bogus"]
    );
}

#[test]
fn removed_event_attributes_are_refused() {
    for name in [
        "acacia-on",
        "acacia-on-stop",
        "acacia-on-capture",
        "acacia-on-stop-capture",
    ] {
        let errors = compile(&document("", &format!(r#"<div {name}="click"></div>"#)))
            .expect_err("event listeners are registered in code, not authored as attributes");
        assert_eq!(
            kinds(&errors),
            [UICompileErrorKind::UnknownAttribute { name: name.into() }],
            "{name}"
        );
    }
}

#[test]
fn an_engine_attribute_the_web_names_otherwise_is_refused() {
    // legacy-rejected-in-test: each engine spelling the web, CSS or an
    // `acacia-` name replaced is an unknown attribute on any element.
    let removed = [
        "focusable",
        "focus-scope",
        "key-claims",
        "navigation-up",
        "navigation-right",
        "navigation-down",
        "navigation-left",
        "digits-only",
        "selection-mode",
        "orientation",
        "popup-anchor",
        "popup-placement",
        "popup-alignment",
        "popup-offset",
        "popup-flip",
        "popup-arrow",
        "dismiss-on-click-away",
        "dismiss-on-escape",
        "tooltip-delay",
        "modal",
        "context-menu-for",
        "context-menu",
        "item-height",
        "estimated-item-height",
        "column-width",
        "overscan",
        "field",
        "sortable",
        "material",
    ];
    for name in removed {
        let errors = compile(&document("", &format!(r#"<div {name}="1"></div>"#)))
            .expect_err("the engine reads no attribute by this name");
        assert_eq!(
            kinds(&errors),
            [UICompileErrorKind::UnknownAttribute { name: name.into() }],
            "{name}"
        );
    }
}

#[test]
fn class_uses_html_ascii_whitespace() {
    let compiled = compile(&document(
        "",
        "<div class=\" alpha&#9;beta&#10;gamma&#12;delta&#13;epsilon zeta&nbsp;eta theta&#11;iota \"></div>",
    ))
    .unwrap();
    let classes: Vec<_> = first(&compiled)
        .classes
        .iter()
        .map(|&class| compiled.string(class))
        .collect();
    assert_eq!(
        classes,
        [
            "alpha",
            "beta",
            "gamma",
            "delta",
            "epsilon",
            "zeta\u{a0}eta",
            "theta\u{b}iota"
        ]
    );
}
