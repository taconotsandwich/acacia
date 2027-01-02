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
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment, UIAuthoringManifest};
use acacia_ui_core::node_document::{UINodeDocument, UINodeKind, UIStyleEntry};
use acacia_ui_style::{CssDropReason, CssProperty, StyleRule};
use uuid::Uuid;

use super::{compile_ui_document, compile_ui_node_document};
use crate::diagnostic::{UICompileErrorKind, UICompileErrors};
use crate::manifest::assemble_authoring_manifest;

/// A package that owns one element, standing in for any engine package a
/// project selects.
const PACKAGE_OWNER: &str = "acacia-test-package";

fn manifest() -> UIAuthoringManifest {
    assemble_authoring_manifest(&[]).expect("the engine's own fragments merge")
}

fn manifest_with_package() -> UIAuthoringManifest {
    let owner = DescriptorKey::new(PACKAGE_OWNER).expect("the package key is valid");
    let extension = DescriptorKey::new("acacia-test-package.ui").expect("the extension key is valid");
    let fragment = UIAuthoringFragment::new(owner, u32::MAX)
        .with_runtime_extension(extension)
        .package_entry(UIAuthoringEntryKind::Element, "gizmo", "test_package_ui")
        .expect("gizmo is a descriptor name");
    assemble_authoring_manifest(&[fragment]).expect("one package merges with the engine")
}

pub(super) fn compile(markup: &str) -> Result<UINodeDocument, UICompileErrors> {
    compile_ui_node_document("ui/test.html", &with_doctype(markup), &manifest())
}

/// `markup` as a page: the doctype shares the first line, so authored line
/// numbers stay what a test wrote.
pub(super) fn with_doctype(markup: &str) -> String {
    format!("<!DOCTYPE html>{markup}")
}

pub(super) fn kinds(errors: &UICompileErrors) -> Vec<UICompileErrorKind> {
    errors.errors().iter().map(|error| error.kind.clone()).collect()
}

/// A document whose body holds `content`, with `definitions` above it.
pub(super) fn document(definitions: &str, content: &str) -> String {
    format!("<html><body>{definitions}{content}</body></html>")
}

/// The tag of every element under the root, in document order.
pub(super) fn tags(document: &UINodeDocument) -> Vec<&str> {
    document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Element(element) => Some(element.tag.as_str()),
            UINodeKind::Text(_) => None,
        })
        .collect()
}

/// The text of every text node, in document order.
pub(super) fn texts(document: &UINodeDocument) -> Vec<&str> {
    document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Text(text) => Some(text.as_str()),
            UINodeKind::Element(_) => None,
        })
        .collect()
}

/// The elements under the body, in order.
pub(super) fn body_children(document: &UINodeDocument) -> Vec<Uuid> {
    let body = *document
        .element(document.root)
        .unwrap()
        .children
        .iter()
        .find(|&&child| document.element(child).is_some())
        .unwrap();
    document.element(body).unwrap().children.clone()
}

/// All parsed inline CSS rules in cascade order.
pub(super) fn inline_rules(document: &UINodeDocument) -> Vec<StyleRule> {
    document
        .parse_inline_stylesheets()
        .into_iter()
        .flat_map(|sheet| sheet.rules.to_vec())
        .collect()
}

/// Every stylesheet link: its `href` and how many inline rules, `@keyframes`
/// and `@font-face` rules precede it.
pub(super) fn links(document: &UINodeDocument) -> Vec<(&str, u32, u32, u32)> {
    let mut rules = 0u32;
    let mut keyframes = 0u32;
    let mut font_faces = 0u32;
    let mut out = Vec::new();
    for entry in &document.styles {
        match entry {
            UIStyleEntry::Inline(css) => {
                let (sheet, _) = acacia_ui_style::parse_stylesheet_with_diagnostics(css);
                for rule in sheet.rules.iter() {
                    rules += rule.selectors.len() as u32;
                }
                keyframes += sheet.keyframes.len() as u32;
                font_faces += sheet.font_faces.len() as u32;
            }
            UIStyleEntry::Link(href) => {
                out.push((href.as_str(), rules, keyframes, font_faces));
            }
        }
    }
    out
}

#[test]
fn compiles_the_html_root_and_body_subtree_with_provenance() {
    let markup = concat!(
        "<html id=\"doc-root\" class=\"doc-root\" acacia-id=\"root-id\" style=\"width: 640px\">\n",
        "<head><title>Ignored</title></head>\n",
        "<body>\n<div id=\"main\" class=\"panel wide\">\n<label>Score</label>\n</div>\n</body>\n</html>\n",
    );
    let document = compile(markup).expect("the document compiles");

    let root = document.root;
    let html = document.element(root).unwrap();
    assert_eq!(html.tag, "html");
    assert_eq!(html.dom_id.as_deref(), Some("doc-root"));
    assert_eq!(html.local_id.as_deref(), Some("root-id"));
    assert_eq!(html.classes, ["doc-root"]);
    assert!(!html.inline_declarations().is_empty());
    let elements: Vec<_> = html
        .children
        .iter()
        .copied()
        .filter(|&id| document.element(id).is_some())
        .collect();
    let [body] = elements.as_slice() else {
        panic!("body is the only element under html");
    };
    let body = *body;
    assert_eq!(document.element(body).unwrap().tag, "body");
    let div = *document
        .element(body)
        .unwrap()
        .children
        .iter()
        .find(|&&child| document.element(child).is_some())
        .unwrap();
    let element = document.element(div).expect("the div is an element");
    assert_eq!(element.dom_id.as_deref(), Some("main"));
    assert_eq!(element.classes, ["panel", "wide"]);
    assert_eq!(document.source_line(div), Some(4));
    assert_eq!(document.source_document, "ui/test.html");
}

#[test]
fn rejects_an_element_no_selected_package_declares() {
    let errors = compile("<html><body><gizmo></gizmo></body></html>").expect_err("gizmo is unknown");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::UnknownElement {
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
            [UICompileErrorKind::UnknownElement { tag: tag.to_owned() }]
        );
    }
}

#[test]
fn a_page_without_a_doctype_is_refused() {
    let errors = compile_ui_document("ui/test.html", "<html><body><div></div></body></html>", &manifest())
        .expect_err("a page without a doctype lays out in quirks mode");

    assert_eq!(kinds(&errors), [UICompileErrorKind::MissingDoctype]);
    assert!(errors.errors()[0].range.is_document());
}

#[test]
fn a_page_whose_doctype_asks_for_quirks_is_refused() {
    let errors = compile_ui_document(
        "ui/test.html",
        "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\"><html><body></body></html>",
        &manifest(),
    )
    .expect_err("a transitional doctype without a system identifier asks for quirks");

    assert_eq!(kinds(&errors), [UICompileErrorKind::MissingDoctype]);
}

#[test]
fn a_page_with_a_doctype_compiles() {
    compile_ui_document(
        "ui/test.html",
        "<!DOCTYPE html><html><body><div></div></body></html>",
        &manifest(),
    )
    .expect("a page with a doctype compiles");
    compile_ui_document("ui/test.html", "<!doctype html><div></div>", &manifest())
        .expect("the doctype is read in any case, and the page needs no html element");
}

#[test]
fn a_selected_package_declares_its_element_and_its_runtime_extension() {
    let document = compile_ui_node_document(
        "ui/test.html",
        "<!DOCTYPE html><html><body><gizmo></gizmo></body></html>",
        &manifest_with_package(),
    )
    .expect("the package's element compiles");

    let requirement = &document.packages[0];
    assert_eq!(requirement.owner, PACKAGE_OWNER);
    assert_eq!(requirement.schema_version, u32::MAX);
    assert_eq!(requirement.runtime_extension.as_deref(), Some("acacia-test-package.ui"));
    let package_element = &document.package_elements[0];
    assert_eq!(package_element.package, 0);
    assert_eq!(
        document
            .element(package_element.element)
            .map(|element| element.tag.as_str()),
        Some("gizmo")
    );
    // Core elements stay out of the package tables.
    assert_eq!(document.package_elements.len(), 1);
}

#[test]
fn records_authoring_identities_and_rejects_bad_ones() {
    let document =
        compile(r#"<html><body><div acacia-id="root"></div></body></html>"#).expect("a valid identity compiles");
    let root = document
        .element_by_local_id("root")
        .expect("the identity resolves to its element");
    assert_eq!(document.element(root).unwrap().local_id.as_deref(), Some("root"));

    let errors = compile(concat!(
        "<html><body>",
        "<div acacia-id=\"\"></div>",
        "<div acacia-id=\"9lives\"></div>",
        "<div acacia-id=\"twice\"></div>",
        "<div acacia-id=\"twice\"></div>",
        "</body></html>"
    ))
    .expect_err("three identities are wrong");

    assert_eq!(
        kinds(&errors),
        [
            UICompileErrorKind::EmptyLocalId,
            UICompileErrorKind::InvalidLocalId {
                value: "9lives".to_owned()
            },
            UICompileErrorKind::DuplicateLocalId {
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

    let rules = inline_rules(&document);
    let selectors: Vec<String> = rules.iter().map(|rule| rule.selectors[0].to_string()).collect();
    assert_eq!(
        selectors,
        [".panel", ".a", ".b"],
        "a selector list becomes one rule each"
    );
    assert_eq!(rules[0].selectors[0].specificity(), [0, 1, 0]);
    assert_eq!(links(&document), [("theme.css", 3, 0, 0)]);

    let div = body_children(&document)[0];
    let inline = document.element(div).unwrap().inline_declarations();
    assert!(matches!(inline[0].parsed(), Some(CssProperty::Width(_))));
    assert_eq!(
        inline[0].value.css(),
        "5px",
        "a compiled declaration keeps the component values the author wrote"
    );
}

#[test]
fn style_blocks_and_stylesheet_links_cascade_in_tree_order() {
    let markup = concat!(
        "<html><head>",
        "<link rel=\"stylesheet\" href=\"base.css\">",
        "<style>.a { width: 1px; }</style>",
        "<link rel=\"stylesheet\" href=\"theme.css\">",
        "<style>.b { width: 2px; } @keyframes pulse { to { opacity: 0; } }",
        "@font-face { font-family: Body; src: url(body.ttf); }</style>",
        "<link rel=\"icon\" href=\"icon.png\">",
        "<link rel=\"stylesheet\" href=\" \">",
        "</head><body><style>.c { width: 3px; }</style>",
        "<link rel=\"stylesheet\" href=\"late.css\"></body></html>"
    );
    let document = compile(markup).expect("the document compiles");

    let selectors: Vec<String> = inline_rules(&document)
        .iter()
        .map(|rule| rule.selectors[0].to_string())
        .collect();
    assert_eq!(selectors, [".a", ".b", ".c"]);
    assert_eq!(
        links(&document),
        [("base.css", 0, 0, 0), ("theme.css", 1, 0, 0), ("late.css", 3, 1, 1)],
        "each linked sheet sits after the inline styles written above it, and only a stylesheet \
         link with an href is one"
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

    let rules: Vec<(String, Option<String>)> = inline_rules(&document)
        .iter()
        .map(|rule| {
            (
                rule.selectors[0].to_string(),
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

    let rules: Vec<(String, Option<String>, Vec<String>)> = inline_rules(&document)
        .iter()
        .map(|rule| {
            (
                rule.selectors[0].to_string(),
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
    let UICompileErrorKind::DroppedCss { diagnostic } = &error.kind else {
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
        "<body><div acacia-id=\"hud\" id=\"hud\"><label acacia-bind-text=\"score\">0</label></div></body></html>"
    );
    let document = compile(markup).expect("the document compiles");
    let bytes = document.to_node_bytes().expect("node binary encodes");
    let (asset, decoded) = UINodeDocument::from_node_bytes(&bytes).expect("the bytes decode");

    assert_eq!(
        acacia_node::engine::node_asset_file(&asset).header.format_version,
        acacia_node::NODE_FILE_FORMAT
    );
    assert_eq!(decoded, document);
    assert_eq!(decoded.manifest_digest, manifest().digest());
}

#[test]
fn the_document_digest_follows_the_selected_packages() {
    let core = compile("<html><body><div></div></body></html>").expect("the document compiles");
    let with_package = compile_ui_node_document(
        "ui/test.html",
        "<!DOCTYPE html><html><body><div></div></body></html>",
        &manifest_with_package(),
    )
    .expect("the same markup compiles against a larger manifest");

    assert_ne!(core.manifest_digest, with_package.manifest_digest);
}

#[test]
fn indentation_is_available_to_css_white_space_processing() {
    let markup = "<div>\n    <span>hi</span>\n  </div>";
    let document = compile(markup).expect("the document compiles");
    let div = body_children(&document)[0];
    let children = &document.element(div).unwrap().children;
    assert_eq!(children.len(), 3);
    assert_eq!(document.text(children[0]), Some("\n    "));
    assert!(document.element(children[1]).is_some());
    assert_eq!(document.text(children[2]), Some("\n  "));
}

#[test]
fn whitespace_between_block_children_is_available_to_css() {
    for separator in [" ", "\n  "] {
        let markup = format!("<html><body><div><label>Name</label>{separator}<div></div></div></body></html>");
        let document = compile(&markup).expect("the document compiles");
        let row = body_children(&document)[0];
        let children = &document.element(row).unwrap().children;
        assert_eq!(children.len(), 3);
        assert_eq!(document.text(children[1]), Some(separator));
    }
}

#[test]
fn whitespace_inside_svg_never_renders_so_it_is_not_compiled() {
    let markup = concat!(
        "<html><body><div> <svg>\n",
        "  <path d=\"M 0 0\"></path>\n  <path d=\"M 1 1\"></path>\n",
        "</svg> </div></body></html>",
    );
    let document = compile(markup).expect("the document compiles");
    let div = body_children(&document)[0];
    let children = &document.element(div).unwrap().children;
    assert_eq!(children.len(), 3, "the whitespace around the svg stays");
    let shapes = &document.element(children[1]).unwrap().children;
    assert_eq!(shapes.len(), 2);
    assert!(shapes.iter().all(|&shape| document.element(shape).is_some()));
}

#[test]
fn whitespace_stays_wherever_its_siblings_can_still_flow() {
    for (body, children) in [
        ("<div>Text <div></div> <div></div></div>", 4),
        ("<span><div></div> <div></div></span>", 3),
        (
            "<acacia-component name=\"x-chip\"><span></span></acacia-component>\
             <div><span></span> <x-chip></x-chip></div>",
            3,
        ),
        (
            "<acacia-component name=\"x-pair\"><div></div> <div></div></acacia-component>\
             <div><x-pair></x-pair></div>",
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
        assert!(matches!(document.node(children[1]).unwrap().kind, UINodeKind::Text(_)));
    }
}

#[test]
fn whitespace_between_inline_replaced_siblings_is_preserved() {
    for body in [
        "<div><img> <img></div>",
        "<div><svg></svg> <svg></svg></div>",
        "<div><canvas></canvas> <canvas></canvas></div>",
        "<div><img> <span>caption</span></div>",
    ] {
        let markup = format!("<html><body>{body}</body></html>");
        let document = compile(&markup).expect("the document compiles");
        let div = body_children(&document)[0];
        let children = &document.element(div).unwrap().children;
        assert_eq!(children.len(), 3, "{body}");
        assert!(
            matches!(document.node(children[1]).unwrap().kind, UINodeKind::Text(_)),
            "{body}"
        );
    }

    // Between block siblings too: whether the space lays out is CSS Text's
    // call at layout, from the computed display and white-space.
    let block_markup = "<html><body><div><div></div> <div></div></div></body></html>";
    let block_doc = compile(block_markup).expect("the document compiles");
    let block_div = body_children(&block_doc)[0];
    let children = &block_doc.element(block_div).unwrap().children;
    assert_eq!(children.len(), 3);
    let UINodeKind::Text(text) = &block_doc.node(children[1]).unwrap().kind else {
        panic!("the space between the blocks is a text node");
    };
    assert_eq!(text, " ");
}
