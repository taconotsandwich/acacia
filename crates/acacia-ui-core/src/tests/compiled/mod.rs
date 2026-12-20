use acacia_binary::typed_payload;
use acacia_core::Asset;
use acacia_ui_api::{UIAuthoringDigest, UIBindingId, UIPropertyId, merge_authoring_fragments};

use super::{
    COMPILED_UI_DOCUMENT_SCHEMA_VERSION, CompiledBinding, CompiledBindingKind, CompiledBindingSlot,
    CompiledBindingTarget, CompiledComponentInstance, CompiledElement, CompiledInstanceId, CompiledLocalId,
    CompiledNode, CompiledNodeId, CompiledNodeKind, CompiledPackageElement, CompiledPackageRequirement, CompiledSource,
    CompiledStringId, CompiledStringsBuilder, CompiledTextSlot, CompiledUIDocument, CompiledUIDocumentError,
    CompiledUIDocumentParts, PayloadRef,
};
use crate::authoring::core_authoring_fragment;
use crate::compiled::{CompiledFontFace, CompiledKeyframes, CompiledStyleRule, CompiledStylesheetLink};

mod binding_targets;
mod conditions;
mod declaration_shapes;
mod selectors;
mod tables;

const BODY: CompiledNodeId = CompiledNodeId::new(0);
const LABEL: CompiledNodeId = CompiledNodeId::new(1);
const TEXT: CompiledNodeId = CompiledNodeId::new(2);

fn digest() -> UIAuthoringDigest {
    merge_authoring_fragments(&[core_authoring_fragment()])
        .expect("the core fragment merges")
        .digest()
}

/// `<body><label acacia-id="score">0</label></body>`, compiled by hand.
fn parts() -> CompiledUIDocumentParts {
    document_parts(&[]).0
}

/// The same fixture, with `components` interned so a test can name the
/// component an instance expanded.
fn document_parts(components: &[&str]) -> (CompiledUIDocumentParts, Vec<CompiledStringId>) {
    let mut strings = CompiledStringsBuilder::new();
    let document = strings.intern("ui/test.html");
    let body = strings.intern("body");
    let label = strings.intern("label");
    let name = strings.intern("score");
    let text = strings.intern("0");
    let named: Vec<CompiledStringId> = components.iter().map(|component| strings.intern(component)).collect();

    let parts = CompiledUIDocumentParts {
        nodes: vec![
            CompiledNode {
                parent: None,
                instance: None,
                kind: CompiledNodeKind::Element(element(body, vec![LABEL])),
            },
            CompiledNode {
                parent: Some(BODY),
                instance: None,
                kind: CompiledNodeKind::Element(CompiledElement {
                    local_id: Some(name),
                    capture_events: acacia_ui_api::UIEventSet::of(
                        acacia_ui_api::UIEventId::Focus,
                        acacia_ui_api::UIEventPhase::Start,
                    ),
                    capture_stop_events: acacia_ui_api::UIEventSet::of(
                        acacia_ui_api::UIEventId::Click,
                        acacia_ui_api::UIEventPhase::End,
                    ),
                    ..element(label, vec![TEXT])
                }),
            },
            CompiledNode {
                parent: Some(LABEL),
                instance: None,
                kind: CompiledNodeKind::Text(text),
            },
        ],
        instances: Vec::new(),
        root: BODY,
        rules: Vec::new(),
        keyframes: Vec::new(),
        font_faces: Vec::new(),
        layer_order: Vec::new(),
        stylesheet_links: Vec::new(),
        local_ids: vec![CompiledLocalId { name, element: LABEL }],
        text_slots: vec![CompiledTextSlot {
            element: LABEL,
            text: Some(TEXT),
        }],
        binding_slots: Vec::new(),
        bindings: Vec::new(),
        item_templates: Vec::new(),
        item_bindings: Vec::new(),
        collection_fields: Vec::new(),
        collection_views: Vec::new(),
        tables: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: digest(),
        source: CompiledSource {
            document,
            locations: vec![crate::compiled::CompiledSourceLocation { document, line: 1 }; 3],
        },
        strings: strings.finish(),
    };
    (parts, named)
}

fn element(tag: CompiledStringId, children: Vec<CompiledNodeId>) -> CompiledElement {
    CompiledElement {
        tag,
        dom_id: None,
        classes: Vec::new(),
        local_id: None,
        attributes: Vec::new(),
        inline_style: Vec::new(),
        on_events: acacia_ui_api::UIEventSet::EMPTY,
        stop_events: acacia_ui_api::UIEventSet::EMPTY,
        capture_events: acacia_ui_api::UIEventSet::EMPTY,
        capture_stop_events: acacia_ui_api::UIEventSet::EMPTY,
        is_select_picker: false,
        children,
    }
}

fn error(parts: CompiledUIDocumentParts) -> CompiledUIDocumentError {
    CompiledUIDocument::new(parts).expect_err("the document is invalid")
}

#[test]
fn a_checked_document_answers_by_identity_and_round_trips() {
    let document = CompiledUIDocument::new(parts()).expect("the parts describe a document");

    assert_eq!(document.element_by_local_id("score"), Some(LABEL));
    assert_eq!(document.text_slot(LABEL).and_then(|slot| slot.text), Some(TEXT));
    assert_eq!(document.text(TEXT), Some("0"));
    assert_eq!(document.source().line(LABEL), Some(1));

    let decoded = CompiledUIDocument::from_bytes(&document.to_bytes()).expect("the bytes decode");
    assert_eq!(decoded, document);
}

#[test]
fn a_document_lists_its_nodes_its_elements_and_its_linked_stylesheets() {
    let (mut parts, named) = document_parts(&["ui/theme.css"]);
    parts.stylesheet_links.push(link(named[0], (0, 0, 0)));
    let document = CompiledUIDocument::new(parts).expect("the parts describe a document");

    assert_eq!(document.nodes().len(), 3);
    assert_eq!(document.nodes()[TEXT.value() as usize].parent, Some(LABEL));
    let label = document.element(LABEL).expect("the label is an element");
    assert_eq!(document.string(label.tag), "label");
    assert_eq!(label.children, [TEXT]);
    assert!(document.element(TEXT).is_none(), "a text node is not an element");
    let links: Vec<&str> = document
        .stylesheet_links()
        .iter()
        .map(|link| document.string(link.href))
        .collect();
    assert_eq!(links, ["ui/theme.css"]);
}

fn link(href: CompiledStringId, (rules, keyframes, font_faces): (u32, u32, u32)) -> CompiledStylesheetLink {
    CompiledStylesheetLink {
        href,
        rules,
        keyframes,
        font_faces,
        layers: 0,
    }
}

/// The fixture with one inline rule, one `@keyframes` rule and one
/// `@font-face` rule for stylesheet links to sit among.
fn styled_parts() -> (CompiledUIDocumentParts, CompiledStringId) {
    let (mut parts, named) = document_parts(&["ui/theme.css"]);
    let name = parts.local_ids[0].name;
    parts.rules.push(CompiledStyleRule {
        selector: acacia_ui_style::parse_selector_list("body").unwrap().remove(0),
        order: 0,
        condition: None,
        containers: Vec::new(),
        layer: Vec::new(),
        declarations: Vec::new(),
    });
    parts.keyframes.push(CompiledKeyframes {
        name,
        blocks: Vec::new(),
    });
    parts.font_faces.push(CompiledFontFace {
        family: name,
        src: named[0],
        weight: 400,
        style: acacia_ui_style::FontStyle::Normal,
    });
    (parts, named[0])
}

#[test]
fn stylesheet_links_sit_in_order_among_the_inline_styles() {
    let (mut parts, href) = styled_parts();
    parts.stylesheet_links = vec![link(href, (0, 0, 0)), link(href, (1, 0, 1)), link(href, (1, 1, 1))];
    let document = CompiledUIDocument::new(parts).expect("every link sits at or after the one before it");
    assert_eq!(
        CompiledUIDocument::from_bytes(&document.to_bytes()).expect("the bytes decode"),
        document
    );
    assert_eq!(document.stylesheet_links()[1], link(href, (1, 0, 1)));
}

#[test]
fn a_stylesheet_link_past_the_inline_styles_is_rejected() {
    for place in [(2, 0, 0), (0, 2, 0), (0, 0, 2)] {
        let (mut parts, href) = styled_parts();
        parts.stylesheet_links = vec![link(href, (1, 1, 1)), link(href, place)];
        assert_eq!(
            error(parts),
            CompiledUIDocumentError::StylesheetLinkOutOfPlace { index: 1 },
            "{place:?} counts past what the document holds"
        );
    }
}

#[test]
fn a_stylesheet_link_before_an_earlier_one_is_rejected() {
    for place in [(0, 1, 1), (1, 0, 1), (1, 1, 0)] {
        let (mut parts, href) = styled_parts();
        parts.stylesheet_links = vec![link(href, (1, 1, 1)), link(href, place)];
        assert_eq!(
            error(parts),
            CompiledUIDocumentError::StylesheetLinkOutOfPlace { index: 1 },
            "{place:?} goes back before the link written above it"
        );
    }
}

#[test]
fn a_stylesheet_link_names_a_string_in_the_table() {
    let mut parts = parts();
    parts.stylesheet_links.push(link(CompiledStringId::new(99), (0, 0, 0)));
    assert_eq!(error(parts), CompiledUIDocumentError::StringOutOfRange { id: 99 });
}

#[test]
fn a_document_with_no_nodes_is_not_a_document() {
    let mut parts = parts();
    parts.nodes.clear();
    parts.local_ids.clear();
    parts.text_slots.clear();
    parts.source.locations.clear();

    assert_eq!(error(parts), CompiledUIDocumentError::EmptyDocument);
}

#[test]
fn the_root_is_a_parentless_element() {
    let mut parts = parts();
    parts.root = TEXT;
    parts.nodes[2].parent = None;
    assert_eq!(error(parts), CompiledUIDocumentError::RootNotAnElement { node: 2 });

    let mut parts = self::parts();
    parts.nodes[0].parent = Some(LABEL);
    assert_eq!(error(parts), CompiledUIDocumentError::RootHasParent { node: 0 });
}

#[test]
fn a_child_that_names_another_parent_is_rejected() {
    let mut parts = parts();
    parts.nodes[1].parent = Some(TEXT);

    assert_eq!(error(parts), CompiledUIDocumentError::ParentMismatch { node: 1 });
}

#[test]
fn a_node_the_root_cannot_reach_is_rejected() {
    let mut parts = parts();
    let CompiledNodeKind::Element(label) = &mut parts.nodes[1].kind else {
        panic!("the label is an element");
    };
    label.children.clear();

    assert_eq!(error(parts), CompiledUIDocumentError::UnreachableNode { node: 2 });
}

#[test]
fn an_index_that_does_not_resolve_is_rejected() {
    let mut parts = parts();
    parts.nodes[2].kind = CompiledNodeKind::Text(CompiledStringId::new(99));
    assert_eq!(error(parts), CompiledUIDocumentError::StringOutOfRange { id: 99 });

    let mut parts = self::parts();
    parts.package_elements.push(CompiledPackageElement {
        element: LABEL,
        entry: core_authoring_fragment().entries()[0].id(),
        package: 0,
    });
    assert_eq!(error(parts), CompiledUIDocumentError::PackageOutOfRange { index: 0 });
}

#[test]
fn one_authoring_identity_names_one_element() {
    let mut parts = parts();
    let name = parts.local_ids[0].name;
    parts.local_ids.push(CompiledLocalId { name, element: BODY });

    assert_eq!(
        error(parts),
        CompiledUIDocumentError::DuplicateLocalId {
            name: "score".to_owned()
        }
    );
}

/// The same fixture, with the label's text bound to the name that identifies
/// it.
fn bound_parts() -> CompiledUIDocumentParts {
    let mut parts = parts();
    parts.binding_slots = vec![CompiledBindingSlot {
        id: UIBindingId::from_name("score"),
        name: parts.local_ids[0].name,
        kind: CompiledBindingKind::Text,
    }];
    parts.bindings = vec![CompiledBinding {
        element: LABEL,
        target: CompiledBindingTarget::Property(UIPropertyId::TEXT),
        slot: 0,
        inverted: false,
    }];
    parts
}

#[test]
fn a_binding_is_reached_by_the_identity_its_name_derives() {
    let document = CompiledUIDocument::new(bound_parts()).expect("the parts describe a document");
    let score = UIBindingId::from_name("score");

    let slot = document.binding_slot(score).expect("the slot resolves");
    assert_eq!(document.string(slot.name), "score");
    assert_eq!(slot.kind, CompiledBindingKind::Text);
    let bound: Vec<CompiledNodeId> = document.bindings_of(score).map(|binding| binding.element).collect();
    assert_eq!(bound, [LABEL], "one write drives what the name was bound to");
    assert_eq!(
        document.binding_slot_of(&document.bindings()[0]).map(|slot| slot.id),
        Some(score),
        "a binding reaches the slot it draws from"
    );
    assert!(
        document.binding_slot(UIBindingId::from_name("lives")).is_none(),
        "a name the document never bound reaches nothing"
    );

    let decoded = CompiledUIDocument::from_bytes(&document.to_bytes()).expect("the bytes decode");
    assert_eq!(decoded, document);
}

#[test]
fn a_binding_slot_says_what_its_own_name_says() {
    let mut parts = bound_parts();
    parts.binding_slots[0].id = UIBindingId::from_name("lives");
    assert_eq!(
        error(parts),
        CompiledUIDocumentError::BindingSlotNotDerived {
            name: "score".to_owned()
        },
        "a consumer deriving the identity from the name would reach nothing"
    );

    let mut parts = bound_parts();
    let slot = parts.binding_slots[0];
    parts.binding_slots.push(slot);
    assert_eq!(
        error(parts),
        CompiledUIDocumentError::DuplicateBindingSlot {
            name: "score".to_owned()
        }
    );

    let mut parts = bound_parts();
    parts.bindings[0].slot = 1;
    assert_eq!(
        error(parts),
        CompiledUIDocumentError::BindingSlotOutOfRange { index: 1 }
    );
}

#[test]
fn a_text_slot_names_a_text_child_of_its_element() {
    let mut parts = parts();
    parts.text_slots[0].element = BODY;

    assert_eq!(
        error(parts),
        CompiledUIDocumentError::TextSlotNotAChild { element: 0, text: 2 }
    );
}

#[test]
fn every_node_carries_its_provenance() {
    let mut parts = parts();
    parts.source.locations.pop();

    assert_eq!(
        error(parts),
        CompiledUIDocumentError::SourceLocationCountMismatch { nodes: 3, locations: 2 }
    );
}

#[test]
fn a_package_requirement_names_strings_in_the_table() {
    let mut parts = parts();
    let owner = parts.strings.len() as u32;
    parts.packages.push(CompiledPackageRequirement {
        owner: CompiledStringId::new(owner),
        schema_version: 1,
        runtime_extension: None,
    });

    assert_eq!(error(parts), CompiledUIDocumentError::StringOutOfRange { id: owner });
}

#[test]
fn bytes_from_another_schema_version_are_refused() {
    let parts = parts();
    let bytes = typed_payload::encode(
        CompiledUIDocument::TYPE_NAME,
        &PayloadRef {
            schema_version: COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1,
            document: &parts,
        },
    )
    .unwrap();

    let error = CompiledUIDocument::from_bytes(&bytes).expect_err("a stale document is rebuilt, not read");
    assert_eq!(
        error,
        CompiledUIDocumentError::UnsupportedSchemaVersion {
            found: COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1,
            expected: COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
        }
    );
    assert_eq!(
        error.to_string(),
        format!(
            "compiled ui document: unsupported version {}; expected {COMPILED_UI_DOCUMENT_SCHEMA_VERSION}",
            COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1
        )
    );
}

#[test]
fn stale_schema_is_reported_before_decoding_its_different_body_layout() {
    let version = COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1;
    let bytes = typed_payload::encode(CompiledUIDocument::TYPE_NAME, &(version, ())).unwrap();
    assert_eq!(
        CompiledUIDocument::from_bytes(&bytes).unwrap_err(),
        CompiledUIDocumentError::UnsupportedSchemaVersion {
            found: version,
            expected: COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
        }
    );
    let malformed = typed_payload::encode(
        CompiledUIDocument::TYPE_NAME,
        &(COMPILED_UI_DOCUMENT_SCHEMA_VERSION, ()),
    )
    .unwrap();
    assert!(matches!(
        CompiledUIDocument::from_bytes(&malformed),
        Err(CompiledUIDocumentError::Decode(_))
    ));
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

/// The parts of the fixture, with `label` expanded inside one component
/// instance nested inside another.
fn nested_instances() -> CompiledUIDocumentParts {
    let (mut parts, named) = document_parts(&["card", "badge"]);
    let (outer, inner) = (named[0], named[1]);
    parts.instances = vec![
        CompiledComponentInstance {
            component: outer,
            parent: None,
            source: crate::compiled::CompiledSourceLocation {
                document: parts.source.document,
                line: 3,
            },
        },
        CompiledComponentInstance {
            component: inner,
            parent: Some(CompiledInstanceId::new(0)),
            source: crate::compiled::CompiledSourceLocation {
                document: parts.source.document,
                line: 4,
            },
        },
    ];
    parts.nodes[1].instance = Some(CompiledInstanceId::new(1));
    parts.nodes[2].instance = Some(CompiledInstanceId::new(1));
    parts
}

#[test]
fn a_node_is_addressed_by_the_instances_it_stands_inside() {
    let document = CompiledUIDocument::new(nested_instances()).expect("the parts describe a document");

    assert_eq!(document.instance_path(BODY), []);
    assert_eq!(
        document.instance_path(LABEL),
        [CompiledInstanceId::new(0), CompiledInstanceId::new(1)],
        "the path is read outermost first"
    );
    let outer = document
        .instance(CompiledInstanceId::new(0))
        .expect("the instance resolves");
    assert_eq!(document.string(outer.component), "card");
}

#[test]
fn one_identity_names_one_element_in_each_expansion() {
    let mut parts = nested_instances();
    let name = parts.local_ids[0].name;
    parts.local_ids.push(CompiledLocalId { name, element: BODY });
    let document = CompiledUIDocument::new(parts).expect("the two scopes are different");

    assert_eq!(
        document.element_by_local_id("score"),
        Some(BODY),
        "the document scope answers for what the document itself named"
    );
    assert_eq!(
        document.element_by_local_id_in(Some(CompiledInstanceId::new(1)), "score"),
        Some(LABEL),
        "an identity in a component body belongs to the expansion holding it"
    );
}

#[test]
fn a_node_in_an_instance_no_one_expanded_is_rejected() {
    let mut parts = parts();
    parts.nodes[1].instance = Some(CompiledInstanceId::new(0));

    assert_eq!(error(parts), CompiledUIDocumentError::InstanceOutOfRange { id: 0 });
}

#[test]
fn an_instance_that_does_not_nest_inside_an_earlier_one_is_rejected() {
    let mut parts = nested_instances();
    parts.instances[0].parent = Some(CompiledInstanceId::new(1));

    assert_eq!(
        error(parts),
        CompiledUIDocumentError::InstanceNotNested { id: 0 },
        "a path that could loop is refused before anyone walks it"
    );
}

#[test]
fn compiled_ui_document_loader_loads_html_imports() {
    use acacia_loader::loader::{AssetLoader, LoadContext};

    let document = CompiledUIDocument::new(parts()).expect("the parts describe a document");
    let bytes = document.to_bytes();
    let mut ctx = LoadContext::new(acacia_core::AssetId::new());
    let loaded = super::CompiledUIDocumentLoader
        .load(&bytes, &mut ctx)
        .expect("compiled document bytes load");
    assert_eq!(loaded, document);
    assert_eq!(super::CompiledUIDocumentLoader.extensions(), ["html"]);
}

#[test]
fn compiled_ui_document_decode_and_encode_errors_expose_binary_source() {
    use std::error::Error;

    let decode_error = CompiledUIDocument::from_bytes(b"not a compiled document").unwrap_err();
    assert!(matches!(decode_error, CompiledUIDocumentError::Decode(_)));
    assert!(
        decode_error
            .source()
            .and_then(|source| source.downcast_ref::<acacia_binary::BinaryError>())
            .is_some()
    );

    let encode_error = CompiledUIDocumentError::Encode(acacia_binary::BinaryError::Serialize("encode failed".into()));
    assert!(
        encode_error
            .source()
            .and_then(|source| source.downcast_ref::<acacia_binary::BinaryError>())
            .is_some()
    );
}
