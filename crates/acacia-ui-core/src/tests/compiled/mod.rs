use acacia_binary::typed_payload;
use acacia_core::Asset;
use acacia_ui_api::{merge_authoring_fragments, UiAuthoringDigest};

use super::{
    CompiledElement, CompiledLocalId, CompiledNode, CompiledNodeId, CompiledNodeKind,
    CompiledPackageElement, CompiledPackageRequirement, CompiledSource, CompiledStringsBuilder,
    CompiledTextSlot, CompiledUiDocument, CompiledUiDocumentError, CompiledUiDocumentParts,
    PayloadRef, COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
};
use crate::authoring::core_authoring_fragment;

const BODY: CompiledNodeId = CompiledNodeId::new(0);
const LABEL: CompiledNodeId = CompiledNodeId::new(1);
const TEXT: CompiledNodeId = CompiledNodeId::new(2);

fn digest() -> UiAuthoringDigest {
    merge_authoring_fragments(&[core_authoring_fragment()])
        .expect("the core fragment merges")
        .digest()
}

/// `<body><label data-acacia-id="score">0</label></body>`, compiled by hand.
fn parts() -> CompiledUiDocumentParts {
    let mut strings = CompiledStringsBuilder::new();
    let document = strings.intern("ui/test.html");
    let body = strings.intern("body");
    let label = strings.intern("label");
    let name = strings.intern("score");
    let text = strings.intern("0");

    CompiledUiDocumentParts {
        nodes: vec![
            CompiledNode {
                parent: None,
                kind: CompiledNodeKind::Element(element(body, vec![LABEL])),
            },
            CompiledNode {
                parent: Some(BODY),
                kind: CompiledNodeKind::Element(CompiledElement {
                    local_id: Some(name),
                    ..element(label, vec![TEXT])
                }),
            },
            CompiledNode {
                parent: Some(LABEL),
                kind: CompiledNodeKind::Text(text),
            },
        ],
        root: BODY,
        rules: Vec::new(),
        stylesheet_links: Vec::new(),
        local_ids: vec![CompiledLocalId {
            name,
            element: LABEL,
        }],
        text_slots: vec![CompiledTextSlot {
            element: LABEL,
            text: Some(TEXT),
        }],
        bindings: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: digest(),
        source: CompiledSource {
            document,
            lines: vec![1, 1, 1],
        },
        strings: strings.finish(),
    }
}

fn element(tag: super::CompiledStringId, children: Vec<CompiledNodeId>) -> CompiledElement {
    CompiledElement {
        tag,
        dom_id: None,
        classes: Vec::new(),
        local_id: None,
        attributes: Vec::new(),
        inline_style: Vec::new(),
        children,
    }
}

fn error(parts: CompiledUiDocumentParts) -> CompiledUiDocumentError {
    CompiledUiDocument::new(parts).expect_err("the document is invalid")
}

#[test]
fn a_checked_document_answers_by_identity_and_round_trips() {
    let document = CompiledUiDocument::new(parts()).expect("the parts describe a document");

    assert_eq!(document.element_by_local_id("score"), Some(LABEL));
    assert_eq!(
        document.text_slot(LABEL).and_then(|slot| slot.text),
        Some(TEXT)
    );
    assert_eq!(document.text(TEXT), Some("0"));
    assert_eq!(document.source().line(LABEL), Some(1));

    let decoded = CompiledUiDocument::from_bytes(&document.to_bytes()).expect("the bytes decode");
    assert_eq!(decoded, document);
}

#[test]
fn a_document_with_no_nodes_is_not_a_document() {
    let mut parts = parts();
    parts.nodes.clear();
    parts.local_ids.clear();
    parts.text_slots.clear();
    parts.source.lines.clear();

    assert_eq!(error(parts), CompiledUiDocumentError::EmptyDocument);
}

#[test]
fn the_root_is_a_parentless_element() {
    let mut parts = parts();
    parts.root = TEXT;
    parts.nodes[2].parent = None;
    assert_eq!(
        error(parts),
        CompiledUiDocumentError::RootNotAnElement { node: 2 }
    );

    let mut parts = self::parts();
    parts.nodes[0].parent = Some(LABEL);
    assert_eq!(
        error(parts),
        CompiledUiDocumentError::RootHasParent { node: 0 }
    );
}

#[test]
fn a_child_that_names_another_parent_is_rejected() {
    let mut parts = parts();
    parts.nodes[1].parent = Some(TEXT);

    assert_eq!(
        error(parts),
        CompiledUiDocumentError::ParentMismatch { node: 1 }
    );
}

#[test]
fn a_node_the_root_cannot_reach_is_rejected() {
    let mut parts = parts();
    let CompiledNodeKind::Element(label) = &mut parts.nodes[1].kind else {
        panic!("the label is an element");
    };
    label.children.clear();

    assert_eq!(
        error(parts),
        CompiledUiDocumentError::UnreachableNode { node: 2 }
    );
}

#[test]
fn an_index_that_does_not_resolve_is_rejected() {
    let mut parts = parts();
    parts.nodes[2].kind = CompiledNodeKind::Text(super::CompiledStringId::new(99));
    assert_eq!(
        error(parts),
        CompiledUiDocumentError::StringOutOfRange { id: 99 }
    );

    let mut parts = self::parts();
    parts.package_elements.push(CompiledPackageElement {
        element: LABEL,
        entry: core_authoring_fragment().entries()[0].id(),
        package: 0,
    });
    assert_eq!(
        error(parts),
        CompiledUiDocumentError::PackageOutOfRange { index: 0 }
    );
}

#[test]
fn one_authoring_identity_names_one_element() {
    let mut parts = parts();
    let name = parts.local_ids[0].name;
    parts.local_ids.push(CompiledLocalId {
        name,
        element: BODY,
    });

    assert_eq!(
        error(parts),
        CompiledUiDocumentError::DuplicateLocalId {
            name: "score".to_owned()
        }
    );
}

#[test]
fn a_text_slot_names_a_text_child_of_its_element() {
    let mut parts = parts();
    parts.text_slots[0].element = BODY;

    assert_eq!(
        error(parts),
        CompiledUiDocumentError::TextSlotNotAChild {
            element: 0,
            text: 2
        }
    );
}

#[test]
fn every_node_carries_its_provenance() {
    let mut parts = parts();
    parts.source.lines.pop();

    assert_eq!(
        error(parts),
        CompiledUiDocumentError::SourceLineCountMismatch { nodes: 3, lines: 2 }
    );
}

#[test]
fn a_package_requirement_names_strings_in_the_table() {
    let mut parts = parts();
    let owner = parts.strings.len() as u32;
    parts.packages.push(CompiledPackageRequirement {
        owner: super::CompiledStringId::new(owner),
        schema_version: 1,
        runtime_extension: None,
    });

    assert_eq!(
        error(parts),
        CompiledUiDocumentError::StringOutOfRange { id: owner }
    );
}

#[test]
fn bytes_from_another_schema_version_are_refused() {
    let parts = parts();
    let bytes = typed_payload::encode(
        CompiledUiDocument::TYPE_NAME,
        &PayloadRef {
            schema_version: COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1,
            document: &parts,
        },
    );

    assert_eq!(
        CompiledUiDocument::from_bytes(&bytes).expect_err("a stale document is rebuilt, not read"),
        CompiledUiDocumentError::UnsupportedSchemaVersion {
            found: COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1,
            expected: COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
        }
    );
}

#[test]
fn strings_are_interned_once() {
    let mut builder = CompiledStringsBuilder::new();
    let first = builder.intern("panel");
    let second = builder.intern("panel");
    let other = builder.intern("label");
    let strings = builder.finish();

    assert_eq!(first, second);
    assert_ne!(first, other);
    assert_eq!(strings.len(), 2);
    assert_eq!(strings.get(first), Some("panel"));
}
