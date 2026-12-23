//! Encoding and decoding [`UINodeDocument`] in `acacia_node::NodeFile`.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_binary::{Table, Value, from_value, to_value};
use acacia_node::{
    NODE_FILE_FORMAT, NodeData, NodeDimension, NodeFile, NodeHeader, NodeSettings, UI_DOCUMENT_COMPONENT,
};
use acacia_ui_api::{UIAuthoringDigest, UIAuthoringEntryId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::binding::{UIBindingSlotDef, UIBindingTarget, UIElementBinding};
use super::collection::{
    UICollectionFieldDef, UICollectionViewDef, UIItemBindingDef, UIItemSource, UIItemTemplateDef, UITableDef,
};
use super::error::UINodeDocumentError;
use super::{
    UI_ELEMENT_COMPONENT, UI_NODE_NAMESPACE, UI_TEMPLATE_COMPONENT, UI_TEXT_COMPONENT, UIComponentInstanceMeta,
    UIElementNode, UINode, UINodeDocument, UINodeInstanceRef, UINodeKind, UIPackageElement, UIPackageRequirement,
    UISourceLocation, UIStyleEntry,
};

#[derive(Serialize, Deserialize)]
struct DocumentComponentWire {
    source_document: String,
    manifest_digest: UIAuthoringDigest,
    #[serde(default)]
    packages: Vec<UIPackageRequirement>,
    #[serde(default)]
    styles: Vec<StyleEntryWire>,
    #[serde(default)]
    binding_slots: Vec<UIBindingSlotDef>,
    #[serde(default)]
    collection_fields: Vec<UICollectionFieldDef>,
    #[serde(default)]
    tables: Vec<UITableDef>,
    #[serde(default)]
    instances: Vec<UIComponentInstanceMeta>,
}

#[derive(Serialize, Deserialize)]
struct StyleEntryWire {
    kind: String,
    value: String,
}

#[derive(Serialize, Deserialize)]
struct ElementBindingWire {
    target: UIBindingTarget,
    slot: u32,
    #[serde(default)]
    inverted: bool,
}

#[derive(Serialize, Deserialize)]
struct ItemBindingWire {
    template: u32,
    target: UIBindingTarget,
    source: UIItemSource,
    #[serde(default)]
    inverted: bool,
}

#[derive(Serialize, Deserialize)]
struct PackageEntryWire {
    entry: UIAuthoringEntryId,
    package: u32,
}

#[derive(Serialize, Deserialize)]
struct ElementComponentWire {
    tag: String,
    #[serde(default)]
    dom_id: Option<String>,
    #[serde(default)]
    classes: Vec<String>,
    #[serde(default)]
    local_id: Option<String>,
    #[serde(default)]
    attributes: Vec<(String, String)>,
    #[serde(default)]
    inline_style_css: Option<String>,
    #[serde(default)]
    is_select_picker: bool,
    #[serde(default)]
    bindings: Vec<ElementBindingWire>,
    #[serde(default)]
    item_bindings: Vec<ItemBindingWire>,
    #[serde(default)]
    collection_view: Option<UICollectionViewDef>,
    #[serde(default)]
    package_entry: Option<PackageEntryWire>,
    #[serde(default)]
    source_document: Option<String>,
    #[serde(default)]
    source_line: u32,
    #[serde(default)]
    instance: Option<UINodeInstanceRef>,
}

#[derive(Serialize, Deserialize)]
struct TextComponentWire {
    text: String,
    #[serde(default)]
    source_document: Option<String>,
    #[serde(default)]
    source_line: u32,
    #[serde(default)]
    instance: Option<UINodeInstanceRef>,
}

#[derive(Serialize, Deserialize)]
struct TemplateComponentWire {
    name: String,
    index: u32,
}

pub(crate) fn encode_node_file(doc: &UINodeDocument) -> Result<NodeFile, UINodeDocumentError> {
    let mut bindings_by_node: HashMap<Uuid, Vec<ElementBindingWire>> = HashMap::new();
    for binding in &doc.bindings {
        bindings_by_node
            .entry(binding.element)
            .or_default()
            .push(ElementBindingWire {
                target: binding.target,
                slot: binding.slot,
                inverted: binding.inverted,
            });
    }
    let mut item_bindings_by_node: HashMap<Uuid, Vec<ItemBindingWire>> = HashMap::new();
    for binding in &doc.item_bindings {
        item_bindings_by_node
            .entry(binding.element)
            .or_default()
            .push(ItemBindingWire {
                template: binding.template,
                target: binding.target,
                source: binding.source,
                inverted: binding.inverted,
            });
    }
    let mut views_by_node: HashMap<Uuid, &UICollectionViewDef> = HashMap::new();
    for view in &doc.collection_views {
        views_by_node.insert(view.element, view);
    }
    let mut package_by_node: HashMap<Uuid, &UIPackageElement> = HashMap::new();
    for entry in &doc.package_elements {
        package_by_node.insert(entry.element, entry);
    }
    let mut template_by_root: HashMap<Uuid, (u32, &str)> = HashMap::new();
    for (index, template) in doc.item_templates.iter().enumerate() {
        template_by_root.insert(template.root, (index as u32, template.name.as_str()));
    }

    let mut order_by_node: HashMap<Uuid, i32> = HashMap::with_capacity(doc.nodes.len());
    for node in &doc.nodes {
        if let UINodeKind::Element(element) = &node.kind {
            for (pos, &child) in element.children.iter().enumerate() {
                order_by_node.insert(child, pos as i32);
            }
        }
    }

    let mut nodes = Vec::with_capacity(doc.nodes.len());
    for (root_order, node) in doc.nodes.iter().enumerate() {
        let mut components = Table::new();
        let source_document = (node.source.document != doc.source_document).then(|| node.source.document.clone());

        if node.id == doc.root {
            let wire = DocumentComponentWire {
                source_document: doc.source_document.clone(),
                manifest_digest: doc.manifest_digest,
                packages: doc.packages.clone(),
                styles: doc
                    .styles
                    .iter()
                    .map(|entry| match entry {
                        UIStyleEntry::Inline(css) => StyleEntryWire {
                            kind: "inline".to_owned(),
                            value: css.clone(),
                        },
                        UIStyleEntry::Link(href) => StyleEntryWire {
                            kind: "link".to_owned(),
                            value: href.clone(),
                        },
                    })
                    .collect(),
                binding_slots: doc.binding_slots.clone(),
                collection_fields: doc.collection_fields.clone(),
                tables: doc.tables.clone(),
                instances: doc.instances.clone(),
            };
            components.insert(
                UI_DOCUMENT_COMPONENT.to_owned(),
                encode_component(node.id, UI_DOCUMENT_COMPONENT, &wire)?,
            );
        }

        if let Some(&(index, name)) = template_by_root.get(&node.id) {
            let wire = TemplateComponentWire {
                name: name.to_owned(),
                index,
            };
            components.insert(
                UI_TEMPLATE_COMPONENT.to_owned(),
                encode_component(node.id, UI_TEMPLATE_COMPONENT, &wire)?,
            );
        }

        let name: Arc<str> = match &node.kind {
            UINodeKind::Element(element) => {
                let wire = ElementComponentWire {
                    tag: element.tag.clone(),
                    dom_id: element.dom_id.clone(),
                    classes: element.classes.clone(),
                    local_id: element.local_id.clone(),
                    attributes: element.attributes.clone(),
                    inline_style_css: element.inline_style_css.clone(),
                    is_select_picker: element.is_select_picker,
                    bindings: bindings_by_node.remove(&node.id).unwrap_or_default(),
                    item_bindings: item_bindings_by_node.remove(&node.id).unwrap_or_default(),
                    collection_view: views_by_node.get(&node.id).copied().cloned(),
                    package_entry: package_by_node.get(&node.id).map(|entry| PackageEntryWire {
                        entry: entry.entry,
                        package: entry.package,
                    }),
                    source_document,
                    source_line: node.source.line,
                    instance: node.instance.clone(),
                };
                components.insert(
                    UI_ELEMENT_COMPONENT.to_owned(),
                    encode_component(node.id, UI_ELEMENT_COMPONENT, &wire)?,
                );
                element
                    .local_id
                    .as_deref()
                    .or(element.dom_id.as_deref())
                    .unwrap_or(&element.tag)
                    .into()
            }
            UINodeKind::Text(text) => {
                let wire = TextComponentWire {
                    text: text.clone(),
                    source_document,
                    source_line: node.source.line,
                    instance: node.instance.clone(),
                };
                components.insert(
                    UI_TEXT_COMPONENT.to_owned(),
                    encode_component(node.id, UI_TEXT_COMPONENT, &wire)?,
                );
                "#text".into()
            }
        };

        let mut data = NodeData::general(node.id, name);
        data.order = order_by_node.get(&node.id).copied().unwrap_or(root_order as i32);
        data.parent = node.parent;
        data.components = components;
        nodes.push(data);
    }

    let header_id = Uuid::new_v5(&UI_NODE_NAMESPACE, format!("doc:{}", doc.source_document).as_bytes());
    Ok(NodeFile {
        header: NodeHeader {
            id: header_id,
            name: doc.source_document.clone(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    })
}

pub(crate) fn decode_node_file(file: &NodeFile) -> Result<UINodeDocument, UINodeDocumentError> {
    if file.nodes.is_empty() {
        return Err(UINodeDocumentError::EmptyDocument);
    }
    let mut root_id: Option<Uuid> = None;
    let mut doc_wire: Option<DocumentComponentWire> = None;

    for node in &file.nodes {
        let is_general = node
            .dimension
            .as_deref()
            .is_some_and(|dim| dim == acacia_node::engine::node_dimension_as_serialized_key(NodeDimension::General));
        if !is_general {
            return Err(UINodeDocumentError::InvalidNodeDimension {
                node: node.id,
                found: node.dimension.as_deref().map(str::to_owned),
            });
        }
        if let Some(value) = node.components.get(UI_DOCUMENT_COMPONENT) {
            if root_id.is_some() {
                return Err(UINodeDocumentError::DuplicateDocumentRoot {
                    component: UI_DOCUMENT_COMPONENT,
                });
            }
            root_id = Some(node.id);
            doc_wire = Some(decode_component(node.id, UI_DOCUMENT_COMPONENT, value)?);
        }
    }

    let (Some(root), Some(doc_wire)) = (root_id, doc_wire) else {
        return Err(UINodeDocumentError::MissingDocumentRoot {
            component: UI_DOCUMENT_COMPONENT,
        });
    };

    let manifest_digest = doc_wire.manifest_digest;
    let styles = doc_wire
        .styles
        .into_iter()
        .map(|entry| match entry.kind.as_str() {
            "inline" => Ok(UIStyleEntry::Inline(entry.value)),
            "link" => Ok(UIStyleEntry::Link(entry.value)),
            other => Err(UINodeDocumentError::InvalidComponentTable {
                node: root,
                component: UI_DOCUMENT_COMPONENT,
                detail: format!("unknown style entry kind '{other}'"),
            }),
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut nodes: Vec<UINode> = Vec::with_capacity(file.nodes.len());
    let mut bindings: Vec<UIElementBinding> = Vec::new();
    let mut item_bindings: Vec<UIItemBindingDef> = Vec::new();
    let mut collection_views: Vec<UICollectionViewDef> = Vec::new();
    let mut package_elements: Vec<UIPackageElement> = Vec::new();
    let mut templates_indexed: Vec<(u32, UIItemTemplateDef)> = Vec::new();
    let mut children_by_parent: HashMap<Uuid, Vec<(i32, usize, Uuid)>> = HashMap::new();

    for (position, data) in file.nodes.iter().enumerate() {
        if let Some(parent) = data.parent {
            children_by_parent
                .entry(parent)
                .or_default()
                .push((data.order, position, data.id));
        }
        if let Some(value) = data.components.get(UI_TEMPLATE_COMPONENT) {
            let wire: TemplateComponentWire = decode_component(data.id, UI_TEMPLATE_COMPONENT, value)?;
            templates_indexed.push((
                wire.index,
                UIItemTemplateDef {
                    name: wire.name,
                    root: data.id,
                },
            ));
        }

        let ui_node = if let Some(value) = data.components.get(UI_ELEMENT_COMPONENT) {
            let wire: ElementComponentWire = decode_component(data.id, UI_ELEMENT_COMPONENT, value)?;
            for binding in wire.bindings {
                bindings.push(UIElementBinding {
                    element: data.id,
                    target: binding.target,
                    slot: binding.slot,
                    inverted: binding.inverted,
                });
            }
            for binding in wire.item_bindings {
                item_bindings.push(UIItemBindingDef {
                    template: binding.template,
                    element: data.id,
                    target: binding.target,
                    source: binding.source,
                    inverted: binding.inverted,
                });
            }
            if let Some(mut view) = wire.collection_view {
                view.element = data.id;
                collection_views.push(view);
            }
            if let Some(entry_wire) = wire.package_entry {
                package_elements.push(UIPackageElement {
                    element: data.id,
                    entry: entry_wire.entry,
                    package: entry_wire.package,
                });
            }
            UINode {
                id: data.id,
                parent: data.parent,
                instance: wire.instance,
                source: UISourceLocation {
                    document: wire.source_document.unwrap_or_else(|| doc_wire.source_document.clone()),
                    line: wire.source_line,
                },
                kind: UINodeKind::Element(UIElementNode {
                    tag: wire.tag,
                    dom_id: wire.dom_id,
                    classes: wire.classes,
                    local_id: wire.local_id,
                    attributes: wire.attributes,
                    inline_style_css: wire.inline_style_css,
                    is_select_picker: wire.is_select_picker,
                    children: Vec::new(),
                }),
            }
        } else if let Some(value) = data.components.get(UI_TEXT_COMPONENT) {
            let wire: TextComponentWire = decode_component(data.id, UI_TEXT_COMPONENT, value)?;
            UINode {
                id: data.id,
                parent: data.parent,
                instance: wire.instance,
                source: UISourceLocation {
                    document: wire.source_document.unwrap_or_else(|| doc_wire.source_document.clone()),
                    line: wire.source_line,
                },
                kind: UINodeKind::Text(wire.text),
            }
        } else {
            return Err(UINodeDocumentError::InvalidComponentTable {
                node: data.id,
                component: UI_ELEMENT_COMPONENT,
                detail: "node carries neither acacia.ui.Element nor acacia.ui.Text".to_owned(),
            });
        };
        nodes.push(ui_node);
    }

    for node in &mut nodes {
        if let UINodeKind::Element(element) = &mut node.kind
            && let Some(children) = children_by_parent.get_mut(&node.id)
        {
            children.sort_by_key(|&(order, pos, _)| (order, pos));
            element.children = children.iter().map(|&(_, _, id)| id).collect();
        }
    }

    templates_indexed.sort_by_key(|(index, _)| *index);
    let mut item_templates = Vec::with_capacity(templates_indexed.len());
    for (expected, (index, template)) in templates_indexed.into_iter().enumerate() {
        if index as usize != expected {
            if (index as usize) < expected {
                return Err(UINodeDocumentError::DuplicateItemTemplate { index });
            }
            return Err(UINodeDocumentError::ItemTemplateOutOfRange { index });
        }
        item_templates.push(template);
    }

    Ok(UINodeDocument {
        root,
        nodes,
        instances: doc_wire.instances,
        styles,
        binding_slots: doc_wire.binding_slots,
        bindings,
        item_templates,
        item_bindings,
        collection_views,
        tables: doc_wire.tables,
        collection_fields: doc_wire.collection_fields,
        packages: doc_wire.packages,
        package_elements,
        manifest_digest,
        source_document: doc_wire.source_document,
    })
}

fn encode_component<T: Serialize>(
    node: Uuid,
    component: &'static str,
    value: &T,
) -> Result<Value, UINodeDocumentError> {
    to_value(value).map_err(|error| UINodeDocumentError::InvalidComponentTable {
        node,
        component,
        detail: error.to_string(),
    })
}

fn decode_component<T: for<'de> Deserialize<'de>>(
    node: Uuid,
    component: &'static str,
    value: &Value,
) -> Result<T, UINodeDocumentError> {
    from_value(value.clone()).map_err(|error| UINodeDocumentError::InvalidComponentTable {
        node,
        component,
        detail: error.to_string(),
    })
}
