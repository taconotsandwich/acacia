use acacia_binary::typed_payload;
use acacia_core::{Asset, AssetId};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_api::{merge_authoring_fragments, UiAuthoringDigest};
use acacia_ui_style::{parse_inline_style, parse_stylesheet, CssProperty, DomAccess};
use serde::Serialize;

use super::{UIDocument, UIDocumentLoader, UiDocumentPackage};
use crate::authoring::core_authoring_fragment;
use crate::compiled::{
    CompiledAttribute, CompiledDeclaration, CompiledElement, CompiledNode, CompiledNodeId,
    CompiledNodeKind, CompiledPackageRequirement, CompiledSource, CompiledStringId,
    CompiledStringsBuilder, CompiledStyleRule, CompiledUiDocument, CompiledUiDocumentParts,
};

/// The one rule the fixture document carries, as its author wrote it.
const RULE: &str = ".a { width: 8px; }";

const BODY: CompiledNodeId = CompiledNodeId::new(0);
const PANEL: CompiledNodeId = CompiledNodeId::new(1);
const TEXT: CompiledNodeId = CompiledNodeId::new(2);

/// The writer's view of the payload, so a test can write a version the runtime
/// refuses.
#[derive(Serialize)]
struct Payload<'a> {
    schema_version: u32,
    document: &'a CompiledUiDocumentParts,
}

fn digest() -> UiAuthoringDigest {
    merge_authoring_fragments(&[core_authoring_fragment()])
        .expect("the core fragment merges")
        .digest()
}

/// `<body><div id="panel" class="a b" data-acacia-id="panel" data-action="play"
/// style="color: red">hi</div></body>`, with one `<style>` rule and one
/// `<link>`, compiled by hand.
fn parts() -> CompiledUiDocumentParts {
    fixture().parts
}

/// The fixture and the string ids a test needs to refer to it by.
struct Fixture {
    parts: CompiledUiDocumentParts,
    owner: CompiledStringId,
    extension: CompiledStringId,
}

fn fixture() -> Fixture {
    let mut strings = CompiledStringsBuilder::new();
    let document = strings.intern("ui/test.html");
    let body = strings.intern("body");
    let div = strings.intern("div");
    let panel = strings.intern("panel");
    let class_a = strings.intern("a");
    let class_b = strings.intern("b");
    let action = strings.intern("data-action");
    let play = strings.intern("play");
    let text = strings.intern("hi");
    let selector = strings.intern(".a");
    let href = strings.intern("ui/theme.css");
    let owner = strings.intern("acacia-video");
    let extension = strings.intern("acacia-video.ui");

    let parts = CompiledUiDocumentParts {
        nodes: vec![
            CompiledNode {
                parent: None,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag: body,
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style: Vec::new(),
                    children: vec![PANEL],
                }),
            },
            CompiledNode {
                parent: Some(BODY),
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag: div,
                    dom_id: Some(panel),
                    classes: vec![class_a, class_b],
                    local_id: Some(panel),
                    attributes: vec![CompiledAttribute {
                        name: action,
                        value: play,
                    }],
                    inline_style: declarations("color: red"),
                    children: vec![TEXT],
                }),
            },
            CompiledNode {
                parent: Some(PANEL),
                kind: CompiledNodeKind::Text(text),
            },
        ],
        root: BODY,
        rules: vec![CompiledStyleRule {
            selector,
            specificity: 1 << 10,
            order: 0,
            declarations: rule_declarations(RULE),
        }],
        stylesheet_links: vec![href],
        local_ids: Vec::new(),
        text_slots: Vec::new(),
        bindings: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: digest(),
        source: CompiledSource {
            document,
            lines: vec![1, 1, 1],
        },
        strings: strings.finish(),
    };
    Fixture {
        parts,
        owner,
        extension,
    }
}

fn declarations(style: &str) -> Vec<CompiledDeclaration> {
    parse_inline_style(style)
}

/// The declarations the compiler writes for a rule: the ones the style parser
/// read out of that rule's source, the places they were written included.
fn rule_declarations(css: &str) -> Vec<CompiledDeclaration> {
    let mut stylesheet = parse_stylesheet(css).expect("the fixture parses");
    stylesheet.rules.remove(0).declarations
}

fn document(parts: CompiledUiDocumentParts) -> CompiledUiDocument {
    CompiledUiDocument::new(parts).expect("the parts describe a document")
}

fn load(bytes: &[u8]) -> Result<UIDocument, acacia_loader::error::AssetError> {
    let mut ctx = LoadContext::new(AssetId::new());
    UIDocumentLoader.load(bytes, &mut ctx)
}

#[test]
fn the_projected_dom_carries_the_identity_the_compiler_resolved() {
    let compiled = document(parts());
    let projected = UIDocument::from_compiled(&compiled);

    assert_eq!(projected.dom.node(0).tag, "body");
    let panel = projected.dom.node(1);
    assert_eq!(panel.tag, "div");
    assert_eq!(panel.id.as_deref(), Some("panel"));
    assert_eq!(panel.classes, vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(panel.local_id.as_deref(), Some("panel"));
    assert_eq!(panel.attribute("data-action"), Some("play"));
    // The structural attributes are the typed slots above, not attributes a
    // consumer has to split or reparse.
    assert_eq!(panel.attribute("class"), None);
    assert_eq!(panel.attribute("style"), None);
    assert_eq!(panel.attributes.len(), 1);
    assert_eq!(projected.dom.node(2).text(), Some("hi"));
    assert_eq!(projected.dom.nodes[1].children, vec![2]);
    assert_eq!(projected.dom.nodes[2].parent, Some(1));
}

#[test]
fn inline_declarations_reach_the_cascade_without_being_reparsed() {
    let compiled = document(parts());
    let projected = UIDocument::from_compiled(&compiled);

    let inline = projected.dom.inline_declarations(1);
    assert_eq!(inline.len(), 1);
    assert!(matches!(inline[0].parsed(), Some(CssProperty::Color(_))));
}

#[test]
fn compiled_rules_rebuild_the_stylesheet_the_author_wrote() {
    let compiled = document(parts());
    let projected = UIDocument::from_compiled(&compiled);

    let expected = parse_stylesheet(RULE).expect("the fixture parses");
    assert_eq!(projected.stylesheets, vec![expected]);
    assert_eq!(projected.css_hrefs, vec!["ui/theme.css".to_owned()]);
}

#[test]
fn a_document_carries_the_packages_a_runtime_must_have_registered() {
    let fixture = fixture();
    let mut parts = fixture.parts;
    parts.packages = vec![CompiledPackageRequirement {
        owner: fixture.owner,
        schema_version: 3,
        runtime_extension: Some(fixture.extension),
    }];

    let projected = UIDocument::from_compiled(&document(parts));
    assert_eq!(
        projected.packages,
        vec![UiDocumentPackage {
            owner: "acacia-video".to_owned(),
            schema_version: 3,
            runtime_extension: Some("acacia-video.ui".to_owned()),
        }]
    );
}

#[test]
fn the_loader_reads_the_bytes_an_import_wrote() {
    let compiled = document(parts());
    let loaded = load(&compiled.to_bytes()).expect("compiled bytes load");

    assert_eq!(loaded.dom.nodes.len(), 3);
    assert_eq!(loaded.dom.node(1).id.as_deref(), Some("panel"));
    assert_eq!(UIDocumentLoader.extensions(), &["html"]);
}

#[test]
fn bytes_from_another_schema_version_do_not_load() {
    let parts = parts();
    let bytes = typed_payload::encode(
        CompiledUiDocument::TYPE_NAME,
        &Payload {
            schema_version: crate::compiled::COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1,
            document: &parts,
        },
    );

    let Err(error) = load(&bytes) else {
        panic!("a document from another schema version is refused");
    };
    assert!(
        error.to_string().contains("schema version"),
        "the refusal names the schema version: {error}"
    );
}

#[test]
fn authored_markup_is_not_a_document() {
    let Err(error) = load(b"<html><body><div>hi</div></body></html>") else {
        panic!("the runtime reads compiled bytes, not markup");
    };
    assert!(!error.to_string().is_empty());
}
