mod attributes;
mod binding;
mod collection;
mod component;
mod identity;
mod panels;
mod select;
mod slot;
mod table;

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment, UiAuthoringManifest};
use acacia_ui_core::compiled::{CompiledNodeId, CompiledNodeKind, CompiledUiDocument};
use acacia_ui_style::{CssDropReason, CssProperty};

use super::compile_ui_document;
use crate::diagnostic::{UiCompileErrorKind, UiCompileErrors};
use crate::manifest::assemble_authoring_manifest;

/// A package that owns one element, standing in for any engine package a
/// project selects.
const PACKAGE_OWNER: &str = "acacia-test-package";

fn manifest() -> UiAuthoringManifest {
    assemble_authoring_manifest(&[]).expect("the engine's own fragments merge")
}

fn manifest_with_package() -> UiAuthoringManifest {
    let owner = DescriptorKey::new(PACKAGE_OWNER).expect("the package key is valid");
    let extension = DescriptorKey::new("acacia-test-package.ui").expect("the extension key is valid");
    let fragment = UiAuthoringFragment::new(owner, u32::MAX)
        .with_runtime_extension(extension)
        .package_entry(UiAuthoringEntryKind::Element, "gizmo", "test_package_ui")
        .expect("gizmo is a descriptor name");
    assemble_authoring_manifest(&[fragment]).expect("one package merges with the engine")
}

pub(super) fn compile(markup: &str) -> Result<CompiledUiDocument, UiCompileErrors> {
    compile_ui_document("ui/test.html", markup, &manifest())
}

pub(super) fn kinds(errors: &UiCompileErrors) -> Vec<UiCompileErrorKind> {
    errors.errors().iter().map(|error| error.kind.clone()).collect()
}

/// A document whose body holds `content`, with `definitions` above it.
pub(super) fn document(definitions: &str, content: &str) -> String {
    format!("<html><body>{definitions}{content}</body></html>")
}

/// The tag of every element under the root, in document order.
pub(super) fn tags(document: &CompiledUiDocument) -> Vec<&str> {
    document
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(index, _)| {
            let id = CompiledNodeId::new(index as u32);
            document.element(id).map(|element| document.string(element.tag))
        })
        .collect()
}

/// The text of every text node, in document order.
pub(super) fn texts(document: &CompiledUiDocument) -> Vec<&str> {
    document
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(index, _)| document.text(CompiledNodeId::new(index as u32)))
        .collect()
}

/// The elements under the body, in order.
pub(super) fn body_children(document: &CompiledUiDocument) -> Vec<CompiledNodeId> {
    let body = document.element(document.root()).unwrap().children[0];
    document.element(body).unwrap().children.clone()
}

#[test]
fn compiles_the_html_root_and_body_subtree_with_provenance() {
    let markup = concat!(
        "<html id=\"doc-root\" class=\"doc-root\" data-acacia-id=\"root-id\" style=\"width: 640px\">\n",
        "<head><title>Ignored</title></head>\n",
        "<body>\n<div id=\"main\" class=\"panel wide\">\n<label>Score</label>\n</div>\n</body>\n</html>\n",
    );
    let document = compile(markup).expect("the document compiles");

    let root = document.root();
    let html = document.element(root).unwrap();
    assert_eq!(document.string(html.tag), "html");
    assert_eq!(document.string(html.dom_id.unwrap()), "doc-root");
    assert_eq!(document.string(html.local_id.unwrap()), "root-id");
    let html_classes: Vec<&str> = html.classes.iter().map(|class| document.string(*class)).collect();
    assert_eq!(html_classes, ["doc-root"]);
    assert!(!html.inline_style.is_empty());
    assert_eq!(html.children.len(), 1, "head is omitted and body is html's child");

    let body = html.children[0];
    assert_eq!(document.string(document.element(body).unwrap().tag), "body");
    let div = document.element(body).unwrap().children[0];
    let element = document.element(div).expect("the div is an element");
    assert_eq!(document.string(element.dom_id.unwrap()), "main");
    let classes: Vec<&str> = element.classes.iter().map(|class| document.string(*class)).collect();
    assert_eq!(classes, ["panel", "wide"]);
    assert_eq!(document.source().line(div), Some(4));
    assert_eq!(document.string(document.source().document), "ui/test.html");
}

#[test]
fn rejects_an_element_no_selected_package_declares() {
    let errors = compile("<html><body><gizmo></gizmo></body></html>").expect_err("gizmo is unknown");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownElement {
            tag: "gizmo".to_owned()
        }]
    );
}

#[test]
fn rejects_removed_panel_and_scroll_view_elements() {
    for tag in ["panel", "scroll-view"] {
        // legacy-rejected-in-test
        let errors = compile(&format!("<html><body><{tag}></{tag}></body></html>"))
            .expect_err("removed element must be rejected");
        assert_eq!(
            kinds(&errors),
            [UiCompileErrorKind::UnknownElement { tag: tag.to_owned() }]
        );
    }
}

#[test]
fn a_selected_package_declares_its_element_and_its_runtime_extension() {
    let document = compile_ui_document(
        "ui/test.html",
        "<html><body><gizmo></gizmo></body></html>",
        &manifest_with_package(),
    )
    .expect("the package's element compiles");

    let requirement = &document.packages()[0];
    assert_eq!(document.string(requirement.owner), PACKAGE_OWNER);
    assert_eq!(requirement.schema_version, u32::MAX);
    assert_eq!(
        document.string(requirement.runtime_extension.unwrap()),
        "acacia-test-package.ui"
    );
    let package_element = &document.package_elements()[0];
    assert_eq!(package_element.package, 0);
    assert_eq!(
        document
            .element(package_element.element)
            .map(|element| document.string(element.tag)),
        Some("gizmo")
    );
    // Core elements stay out of the package tables.
    assert_eq!(document.package_elements().len(), 1);
}

#[test]
fn records_authoring_identities_and_rejects_bad_ones() {
    let document =
        compile(r#"<html><body><div data-acacia-id="root"></div></body></html>"#).expect("a valid identity compiles");
    let root = document
        .element_by_local_id("root")
        .expect("the identity resolves to its element");
    assert_eq!(
        document.element(root).unwrap().local_id.map(|id| document.string(id)),
        Some("root")
    );

    let errors = compile(concat!(
        "<html><body>",
        "<div data-acacia-id=\"\"></div>",
        "<div data-acacia-id=\"9lives\"></div>",
        "<div data-acacia-id=\"twice\"></div>",
        "<div data-acacia-id=\"twice\"></div>",
        "</body></html>"
    ))
    .expect_err("three identities are wrong");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::EmptyLocalId,
            UiCompileErrorKind::InvalidLocalId {
                value: "9lives".to_owned()
            },
            UiCompileErrorKind::DuplicateLocalId {
                value: "twice".to_owned()
            },
        ]
    );
}

#[test]
fn text_slots_cover_replaceable_text_only() {
    let document = compile(concat!(
        "<html><body>",
        "<label>Score</label>",
        "<div></div>",
        "<p>mixed<span>child</span></p>",
        "</body></html>"
    ))
    .expect("the document compiles");

    let body = body_children(&document);
    let (label, empty, mixed) = (body[0], body[1], body[2]);
    let slot = document.text_slot(label).expect("authored text is a slot");
    assert_eq!(document.text(slot.text.unwrap()), Some("Score"));
    assert!(
        document.text_slot(empty).is_some_and(|slot| slot.text.is_none()),
        "an empty element is a slot with nothing in it yet"
    );
    assert!(
        document.text_slot(mixed).is_none(),
        "replacing text under element children would delete authored content"
    );
}

#[test]
fn inline_styles_and_style_blocks_are_compiled_once() {
    let markup = concat!(
        "<html><head>",
        "<style>.panel { width: 100px; } .a, .b { height: 10px; }</style>",
        "<link rel=\"stylesheet\" href=\"theme.css\">",
        "</head><body><div style=\"width: 5px\"></div></body></html>"
    );
    let document = compile(markup).expect("the document compiles");

    let selectors: Vec<String> = document.rules().iter().map(|rule| rule.selector.to_string()).collect();
    assert_eq!(
        selectors,
        [".panel", ".a", ".b"],
        "a selector list becomes one rule each"
    );
    let orders: Vec<u32> = document.rules().iter().map(|rule| rule.order).collect();
    assert_eq!(orders, [0, 1, 2]);
    assert!(document.rules()[0].selector.specificity() > 0);
    assert_eq!(document.stylesheet_links().collect::<Vec<_>>(), ["theme.css"]);

    let div = body_children(&document)[0];
    let inline = &document.element(div).unwrap().inline_style;
    assert!(matches!(inline[0].parsed(), Some(CssProperty::Width(_))));
    assert_eq!(
        inline[0].value.css(),
        "5px",
        "a compiled declaration keeps the component values the author wrote"
    );
}

#[test]
fn a_media_block_compiles_its_condition_beside_every_rule_it_holds() {
    let markup = concat!(
        "<html><head><style>",
        ".panel { width: 100px; }",
        "@media screen and (min-width: 40em) { .panel, .wide { width: 50%; } }",
        "</style></head><body></body></html>"
    );
    let document = compile(markup).expect("the document compiles");

    let rules: Vec<(String, Option<String>)> = document
        .rules()
        .iter()
        .map(|rule| {
            (
                rule.selector.to_string(),
                rule.condition.as_ref().map(ToString::to_string),
            )
        })
        .collect();
    assert_eq!(
        rules,
        [
            (".panel".to_owned(), None),
            (".panel".to_owned(), Some("(min-width: 640px)".to_owned())),
            (".wide".to_owned(), Some("(min-width: 640px)".to_owned())),
        ],
        "every rule of a block carries the block's condition, written the way the runtime reads it back"
    );
}

#[test]
fn a_container_block_compiles_its_condition_beside_every_rule_it_holds() {
    let markup = concat!(
        "<html><head><style>",
        "@container card (min-inline-size: 40em) {",
        "  @media (min-width: 600px) { .panel { width: 50%; } }",
        "}",
        "</style></head><body></body></html>"
    );
    let document = compile(markup).expect("the document compiles");

    let rules: Vec<(String, Option<String>, Vec<String>)> = document
        .rules()
        .iter()
        .map(|rule| {
            (
                rule.selector.to_string(),
                rule.condition.as_ref().map(ToString::to_string),
                rule.containers.iter().map(ToString::to_string).collect(),
            )
        })
        .collect();
    assert_eq!(
        rules,
        [(
            ".panel".to_owned(),
            Some("(min-width: 600px)".to_owned()),
            vec!["card (min-width: 640px)".to_owned()],
        )],
        "a rule carries every block it stands inside, each written the way the runtime reads it back"
    );
}

#[test]
fn dropped_css_is_reported_on_the_authored_line() {
    let markup =
        "<html>\n<head>\n<style>\n.panel { width: 100px; wiggle: 3px; }\n</style>\n</head>\n<body></body>\n</html>\n";
    let errors = compile(markup).expect_err("an unknown property is not silently ignored");

    let [error] = errors.errors() else {
        panic!("one dropped declaration, got {errors}");
    };
    let UiCompileErrorKind::DroppedCss { diagnostic } = &error.kind else {
        panic!("the error names the dropped CSS, got {error}");
    };
    assert_eq!(diagnostic.reason, CssDropReason::UnknownProperty);
    assert_eq!(diagnostic.property.as_deref(), Some("wiggle"));
    assert_eq!(error.line(), 4);
}

#[test]
fn a_compiled_document_survives_a_byte_round_trip() {
    let markup = concat!(
        "<html><head><style>#hud { width: 10px; }</style></head>",
        "<body><div data-acacia-id=\"hud\" id=\"hud\"><label data-bind-text=\"score\">0</label></div></body></html>"
    );
    let document = compile(markup).expect("the document compiles");
    let decoded = CompiledUiDocument::from_bytes(&document.to_bytes()).expect("the bytes decode");

    assert_eq!(decoded, document);
    assert_eq!(decoded.manifest_digest(), manifest().digest());
}

#[test]
fn the_document_digest_follows_the_selected_packages() {
    let core = compile("<html><body><div></div></body></html>").expect("the document compiles");
    let with_package = compile_ui_document(
        "ui/test.html",
        "<html><body><div></div></body></html>",
        &manifest_with_package(),
    )
    .expect("the same markup compiles against a larger manifest");

    assert_ne!(core.manifest_digest(), with_package.manifest_digest());
}

#[test]
fn indentation_between_elements_is_not_authored_text() {
    let markup = "<html>\n<body>\n  <div>\n    <span>hi</span>\n  </div>\n</body>\n</html>\n";
    let document = compile(markup).expect("the document compiles");
    let div = body_children(&document)[0];

    let children = &document.element(div).unwrap().children;
    assert_eq!(children.len(), 1, "only the span is a child");
    assert!(matches!(
        document.node(children[0]).unwrap().kind,
        CompiledNodeKind::Element(_)
    ));
}

#[test]
fn whitespace_among_boxes_that_can_never_share_a_line_is_indentation() {
    for separator in [" ", "\n  "] {
        let markup = format!("<html><body><div><label>Name</label>{separator}<div></div></div></body></html>");
        let document = compile(&markup).expect("the document compiles");
        let row = body_children(&document)[0];
        let children = &document.element(row).unwrap().children;
        assert_eq!(children.len(), 2, "only the label and the box are children");
    }
}

#[test]
fn whitespace_stays_wherever_its_siblings_can_still_flow() {
    for (body, children) in [
        ("<div>Text <div></div> <div></div></div>", 4),
        ("<span><div></div> <div></div></span>", 3),
        (
            "<ui-component name=\"chip\"><span></span></ui-component>\
             <div><span></span> <ui-use component=\"chip\"></ui-use></div>",
            3,
        ),
        (
            "<ui-component name=\"pair\"><div></div> <div></div></ui-component>\
             <div><ui-use component=\"pair\"></ui-use></div>",
            3,
        ),
    ] {
        let markup = format!("<html><body>{body}</body></html>");
        let document = compile(&markup).expect("the document compiles");
        let holder = body_children(&document)[0];
        assert_eq!(document.element(holder).unwrap().children.len(), children, "{body}");
    }
}

#[test]
fn whitespace_between_sibling_elements_survives_for_runtime_inline_layout() {
    for separator in [" ", "\n  "] {
        let markup = format!("<html><body><div><span>First</span>{separator}<span>second</span></div></body></html>");
        let document = compile(&markup).expect("the document compiles");
        let div = body_children(&document)[0];
        let children = &document.element(div).unwrap().children;
        assert_eq!(children.len(), 3);
        assert!(matches!(
            document.node(children[1]).unwrap().kind,
            CompiledNodeKind::Text(_)
        ));
    }
}
