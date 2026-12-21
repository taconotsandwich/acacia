use std::collections::HashMap;

use acacia_node::NodeAsset;
use acacia_ui_core::node_document::{
    UI_NODE_NAMESPACE, UIElementNode, UINode, UINodeDocument, UINodeKind, UISourceLocation, format_inline_style,
};
use acacia_ui_core::{DomNodeKind, DomTree};
use acacia_ui_style::Stylesheet;
use uuid::Uuid;

pub fn from_dom(dom: DomTree, sheets: Vec<Stylesheet>) -> NodeAsset {
    assert!(
        sheets.is_empty(),
        "from_dom only supports empty stylesheet slices; author inline <style> via compile()"
    );
    let ids: Vec<Uuid> = (0..dom.nodes.len())
        .map(|index| {
            Uuid::new_v5(
                &UI_NODE_NAMESPACE,
                format!("tests/fixture.html:node:{index}").as_bytes(),
            )
        })
        .collect();
    let nodes = dom
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| UINode {
            id: ids[index],
            parent: node.parent.map(|parent| ids[parent as usize]),
            instance: None,
            source: UISourceLocation {
                document: "tests/fixture.html".to_owned(),
                line: 1,
            },
            kind: match &node.kind {
                DomNodeKind::Text(text) => UINodeKind::Text(text.clone()),
                DomNodeKind::Element => UINodeKind::Element(UIElementNode {
                    tag: node.tag.clone(),
                    dom_id: node.id.clone(),
                    local_id: node.local_id.clone(),
                    classes: node.classes.clone(),
                    attributes: node.attributes.clone(),
                    inline_style_css: (!node.inline_style.is_empty()).then(|| format_inline_style(&node.inline_style)),
                    is_select_picker: node.is_select_picker,
                    children: node.children.iter().map(|&c| ids[c as usize]).collect(),
                }),
            },
        })
        .collect();
    let doc = UINodeDocument {
        root: ids[dom.root as usize],
        nodes,
        instances: Vec::new(),
        styles: Vec::new(),
        binding_slots: Vec::new(),
        bindings: Vec::new(),
        item_templates: Vec::new(),
        item_bindings: Vec::new(),
        collection_views: Vec::new(),
        tables: Vec::new(),
        collection_fields: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap().digest(),
        source_document: "tests/fixture.html".to_owned(),
    };
    doc.to_node_asset().expect("fixture node asset encodes")
}

pub fn dom(asset: &NodeAsset) -> DomTree {
    let document = UINodeDocument::from_node_asset(asset).expect("valid UI node asset");
    let index_by_id: HashMap<Uuid, u32> = document
        .nodes
        .iter()
        .enumerate()
        .map(|(idx, node)| (node.id, idx as u32))
        .collect();
    let nodes = document
        .nodes
        .iter()
        .map(|node| match &node.kind {
            UINodeKind::Text(text) => {
                let mut out = acacia_ui_core::DomNode::new_text(text);
                out.parent = node.parent.and_then(|parent| index_by_id.get(&parent).copied());
                out
            }
            UINodeKind::Element(el) => acacia_ui_core::DomNode {
                kind: DomNodeKind::Element,
                tag: el.tag.clone(),
                id: el.dom_id.clone(),
                classes: el.classes.clone(),
                local_id: el.local_id.clone(),
                attributes: el.attributes.clone(),
                inline_style: el.inline_declarations(),
                is_select_picker: el.is_select_picker,
                parent: node.parent.and_then(|parent| index_by_id.get(&parent).copied()),
                children: el
                    .children
                    .iter()
                    .filter_map(|child| index_by_id.get(child).copied())
                    .collect(),
            },
        })
        .collect();
    DomTree::from_nodes(nodes, index_by_id[&document.root])
}
