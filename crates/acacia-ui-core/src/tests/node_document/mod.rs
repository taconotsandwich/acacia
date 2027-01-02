use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, remap_descendant_id};
use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId, UIPropertyId, merge_authoring_fragments};
use uuid::Uuid;

use crate::authoring::core_authoring_fragment;
use crate::node_document::{
    UI_NODE_NAMESPACE, UIBindingKind, UIBindingSlotDef, UIBindingTarget, UICollectionFieldDef, UICollectionViewDef,
    UIComponentInstanceMeta, UIElementBinding, UIElementNode, UIItemBindingDef, UIItemSource, UIItemTemplateDef,
    UINode, UINodeDocument, UINodeDocumentError, UINodeInstanceRef, UINodeKind, UIPackageRequirement, UISourceLocation,
    UIStyleEntry, UITableColumnDef, UITableDef,
};

fn test_digest() -> acacia_ui_api::UIAuthoringDigest {
    merge_authoring_fragments(&[core_authoring_fragment()])
        .expect("core fragment assembles")
        .digest()
}

fn id(label: &str) -> Uuid {
    Uuid::new_v5(&UI_NODE_NAMESPACE, label.as_bytes())
}

fn sample_document() -> UINodeDocument {
    let html = id("html");
    let body = id("body");
    let label = id("label");
    let text = id("text");
    let source = UISourceLocation {
        document: "project://assets/ui/sample.html".to_owned(),
        line: 1,
    };
    UINodeDocument {
        root: html,
        nodes: vec![
            UINode {
                id: html,
                parent: None,
                instance: None,
                source: source.clone(),
                kind: UINodeKind::Element(UIElementNode {
                    tag: "html".to_owned(),
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style_css: None,
                    is_select_picker: false,
                    children: vec![body],
                }),
            },
            UINode {
                id: body,
                parent: Some(html),
                instance: None,
                source: source.clone(),
                kind: UINodeKind::Element(UIElementNode {
                    tag: "body".to_owned(),
                    dom_id: None,
                    classes: vec!["root".to_owned()],
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style_css: Some("display: flex; --depth: 0".to_owned()),
                    is_select_picker: false,
                    children: vec![label],
                }),
            },
            UINode {
                id: label,
                parent: Some(body),
                instance: None,
                source: UISourceLocation {
                    line: 4,
                    ..source.clone()
                },
                kind: UINodeKind::Element(UIElementNode {
                    tag: "label".to_owned(),
                    dom_id: Some("title".to_owned()),
                    classes: Vec::new(),
                    local_id: Some("title".to_owned()),
                    attributes: vec![("data-role".to_owned(), "heading".to_owned())],
                    inline_style_css: None,
                    is_select_picker: false,
                    children: vec![text],
                }),
            },
            UINode {
                id: text,
                parent: Some(label),
                instance: None,
                source: UISourceLocation { line: 4, ..source },
                kind: UINodeKind::Text("Hello".to_owned()),
            },
        ],
        instances: Vec::new(),
        styles: vec![
            UIStyleEntry::Inline(".root { color: #fff; }".to_owned()),
            UIStyleEntry::Link("theme.css".to_owned()),
            UIStyleEntry::Inline("label { font-size: 14px; }".to_owned()),
        ],
        binding_slots: vec![
            UIBindingSlotDef {
                id: UIBindingId::from_name("title"),
                name: "title".to_owned(),
                kind: UIBindingKind::Text,
            },
            UIBindingSlotDef {
                id: UIBindingId::from_name("depth"),
                name: "depth".to_owned(),
                kind: UIBindingKind::Number,
            },
        ],
        bindings: vec![
            UIElementBinding {
                element: body,
                target: UIBindingTarget::CustomProperty { declaration: 1 },
                slot: 1,
                inverted: false,
            },
            UIElementBinding {
                element: label,
                target: UIBindingTarget::Property(UIPropertyId::TEXT),
                slot: 0,
                inverted: false,
            },
        ],
        item_templates: Vec::new(),
        item_bindings: Vec::new(),
        collection_views: Vec::new(),
        tables: Vec::new(),
        collection_fields: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: test_digest(),
        source_document: "project://assets/ui/sample.html".to_owned(),
    }
}

#[test]
fn node_file_and_binary_round_trip_preserve_document() {
    let doc = sample_document();
    let node_file = doc.to_node_file().expect("document encodes to NodeFile");
    assert_eq!(node_file.header.format_version, NODE_FILE_FORMAT);
    assert!(node_file.is_ui_document());

    let decoded_from_file = UINodeDocument::from_node_file(&node_file).expect("decodes from NodeFile");
    assert_eq!(decoded_from_file, doc);

    let bytes = doc.to_node_bytes().expect("encodes to packed NodeAsset bytes");
    let (asset, decoded_from_bytes) = UINodeDocument::from_node_bytes(&bytes).expect("decodes from packed bytes");
    assert_eq!(
        acacia_node::engine::node_asset_file(&asset).header.format_version,
        NODE_FILE_FORMAT
    );
    assert_eq!(decoded_from_bytes, doc);
    assert_eq!(decoded_from_bytes.stylesheet_links(), vec!["theme.css"]);

    let sheets = decoded_from_bytes.parse_inline_stylesheets();
    assert_eq!(sheets.len(), 3, "inline run, linked slot, trailing inline run");
    assert_eq!(sheets[0].rules.len(), 1);
    assert!(sheets[1].rules.is_empty());
    assert_eq!(sheets[2].rules.len(), 1);
}

#[test]
fn non_ui_node_file_is_rejected_with_missing_document_root() {
    let plain = NodeFile {
        header: NodeHeader {
            id: id("plain"),
            name: "plain".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData::general(id("n0"), "Plain")],
    };
    assert!(!plain.is_ui_document());
    assert_eq!(
        UINodeDocument::from_node_file(&plain),
        Err(UINodeDocumentError::MissingDocumentRoot {
            component: acacia_node::UI_DOCUMENT_COMPONENT
        })
    );
}

#[test]
fn component_instance_nodes_round_trip_with_remapped_uuids() {
    let mut doc = sample_document();
    let body = id("body");
    let source_root = id("comp-source-root");
    let source_child = id("comp-source-child");
    let inst_root = id("comp-inst-0");
    let inst_child = remap_descendant_id(inst_root, source_child);
    let source_path = "project://assets/ui/badge.html#x-badge".to_owned();

    doc.instances.push(UIComponentInstanceMeta {
        id: inst_root,
        component: "x-badge".to_owned(),
        source_path: source_path.clone(),
        parent: None,
        source: UISourceLocation {
            document: doc.source_document.clone(),
            line: 7,
        },
    });
    if let UINodeKind::Element(body_el) = &mut doc.nodes[1].kind {
        body_el.children.push(inst_root);
    }
    doc.nodes.push(UINode {
        id: inst_root,
        parent: Some(body),
        instance: Some(UINodeInstanceRef {
            instance_root: inst_root,
            source_path: source_path.clone(),
            source_node: source_root,
            is_root: true,
        }),
        source: UISourceLocation {
            document: "project://assets/ui/badge.html".to_owned(),
            line: 3,
        },
        kind: UINodeKind::Element(UIElementNode {
            tag: "span".to_owned(),
            dom_id: None,
            classes: vec!["badge".to_owned()],
            local_id: Some("badge".to_owned()),
            attributes: Vec::new(),
            inline_style_css: None,
            is_select_picker: false,
            children: vec![inst_child],
        }),
    });
    doc.nodes.push(UINode {
        id: inst_child,
        parent: Some(inst_root),
        instance: Some(UINodeInstanceRef {
            instance_root: inst_root,
            source_path,
            source_node: source_child,
            is_root: false,
        }),
        source: UISourceLocation {
            document: "project://assets/ui/badge.html".to_owned(),
            line: 3,
        },
        kind: UINodeKind::Text("ok".to_owned()),
    });

    let bytes = doc.to_node_bytes().expect("component instance doc encodes");
    let (_, decoded) = UINodeDocument::from_node_bytes(&bytes).expect("component instance doc decodes");
    assert_eq!(decoded.instance_path(inst_root), vec![inst_root]);
    assert_eq!(decoded.instance_path(inst_child), vec![inst_root]);
    assert_eq!(
        decoded.element_by_local_id_in(Some(inst_root), "badge"),
        Some(inst_root)
    );
    assert_eq!(decoded.element_by_local_id("badge"), None);
}

#[test]
fn collection_templates_and_tables_round_trip() {
    let mut doc = sample_document();
    let body = id("body");
    let table = id("table");
    let thead = id("thead");
    let header_tr = id("header-tr");
    let header_th = id("header-th");
    let row_tr = id("row-tr");
    let row_td = id("row-td");
    let source = UISourceLocation {
        document: doc.source_document.clone(),
        line: 10,
    };

    if let UINodeKind::Element(body_el) = &mut doc.nodes[1].kind {
        body_el.children.push(table);
    }
    let field_id = UICollectionFieldId::from_name("name");
    let collection_id = UICollectionId::from_name("rows");
    doc.collection_fields.push(UICollectionFieldDef {
        id: field_id,
        name: "name".to_owned(),
        kind: UIBindingKind::Text,
    });
    doc.item_templates.push(UIItemTemplateDef {
        name: "row".to_owned(),
        root: row_tr,
    });
    doc.item_bindings.push(UIItemBindingDef {
        template: 0,
        element: row_td,
        target: UIBindingTarget::Property(UIPropertyId::TEXT),
        source: UIItemSource::Field(field_id),
        inverted: false,
    });
    doc.collection_views.push(UICollectionViewDef {
        element: table,
        collection: collection_id,
        name: "rows".to_owned(),
        template: 0,
        overscan: Some(4),
    });
    doc.tables.push(UITableDef {
        view: table,
        header: header_tr,
        columns: vec![UITableColumnDef {
            name: "name".to_owned(),
            header: header_th,
            cell: row_td,
            field: field_id,
            sortable: true,
        }],
    });
    doc.packages.push(UIPackageRequirement {
        owner: "acacia-video".to_owned(),
        schema_version: 0,
        runtime_extension: Some("acacia.video.ui".to_owned()),
    });

    for (node_id, parent, tag, children) in [
        (table, Some(body), "table", vec![thead]),
        (thead, Some(table), "thead", vec![header_tr]),
        (header_tr, Some(thead), "tr", vec![header_th]),
        (header_th, Some(header_tr), "th", vec![]),
        (row_tr, None, "tr", vec![row_td]),
        (row_td, Some(row_tr), "td", vec![]),
    ] {
        doc.nodes.push(UINode {
            id: node_id,
            parent,
            instance: None,
            source: source.clone(),
            kind: UINodeKind::Element(UIElementNode {
                tag: tag.to_owned(),
                dom_id: None,
                classes: Vec::new(),
                local_id: None,
                attributes: Vec::new(),
                inline_style_css: None,
                is_select_picker: false,
                children,
            }),
        });
    }

    let bytes = doc.to_node_bytes().expect("table doc encodes");
    let (_, decoded) = UINodeDocument::from_node_bytes(&bytes).expect("table doc decodes");
    assert_eq!(decoded, doc);
}

#[test]
fn validation_rejects_broken_invariants() {
    let mut empty = sample_document();
    empty.nodes.clear();
    assert_eq!(empty.validate(), Err(UINodeDocumentError::EmptyDocument));

    let mut bad_slot = sample_document();
    bad_slot.binding_slots[0].id = UIBindingId::from_name("other");
    assert_eq!(
        bad_slot.validate(),
        Err(UINodeDocumentError::BindingSlotNotDerived {
            name: "title".to_owned()
        })
    );

    let mut bad_target = sample_document();
    bad_target.bindings[1].target = UIBindingTarget::CustomProperty { declaration: 99 };
    assert!(matches!(
        bad_target.validate(),
        Err(UINodeDocumentError::InvalidBindingTarget { .. })
    ));

    let mut bad_inst = sample_document();
    let a = id("a");
    let b = id("b");
    bad_inst.instances.push(UIComponentInstanceMeta {
        id: a,
        component: "x-a".to_owned(),
        source_path: "a.html#x-a".to_owned(),
        parent: Some(b),
        source: UISourceLocation::default(),
    });
    bad_inst.instances.push(UIComponentInstanceMeta {
        id: b,
        component: "x-b".to_owned(),
        source_path: "b.html#x-b".to_owned(),
        parent: None,
        source: UISourceLocation::default(),
    });
    assert_eq!(
        bad_inst.validate(),
        Err(UINodeDocumentError::InstanceNotNested { instance: a })
    );
}
