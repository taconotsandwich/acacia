use super::{GraphDocumentApplyError, GraphSourceDocument, GraphSourceEdit};
use crate::{
    GraphDocument, GraphEdge, GraphElementId, GraphGroup, GraphNode, GraphNote, GraphPort,
    GraphVariable, NodeId, OpaqueTable, PropertyMap,
};
use acacia_api_desc::DescriptorRef;
use serde::Serialize;
use std::collections::BTreeMap;

pub(super) fn splice_header_changes(
    source: &GraphSourceDocument,
    candidate: &GraphDocument,
    edit: &mut GraphSourceEdit<'_>,
) -> Result<(), GraphDocumentApplyError> {
    if source.graph.format_version != candidate.format_version {
        replace_header_scalar(
            source,
            edit,
            "format_version",
            candidate.format_version.to_string(),
        )?;
    }
    if source.graph.id != candidate.id {
        replace_header_scalar(
            source,
            edit,
            "graph_id",
            toml::Value::String(candidate.id.to_string()).to_string(),
        )?;
    }
    if source.graph.domain != candidate.domain {
        replace_header_scalar(
            source,
            edit,
            "domain",
            toml::Value::String(candidate.domain.key.to_string()).to_string(),
        )?;
    }
    if source.graph.domain_version != candidate.domain_version {
        replace_header_scalar(
            source,
            edit,
            "domain_version",
            candidate.domain_version.to_string(),
        )?;
    }

    let mut additions = String::new();
    for (key, old_value) in &source.graph.settings {
        match candidate.settings.get(key) {
            None => {
                let span = source.index.settings.get(key).ok_or_else(|| {
                    GraphDocumentApplyError::MissingSpan {
                        kind: "setting",
                        id: key.to_string(),
                    }
                })?;
                edit.splice(span.0.clone(), Vec::new());
            }
            Some(new_value) if new_value != old_value => {
                let span = source.index.settings.get(key).ok_or_else(|| {
                    GraphDocumentApplyError::MissingSpan {
                        kind: "setting",
                        id: key.to_string(),
                    }
                })?;
                edit.splice(span.0.clone(), serialize_setting(key, new_value)?);
            }
            Some(_) => {}
        }
    }
    for (key, value) in &candidate.settings {
        if !source.graph.settings.contains_key(key) {
            additions.push_str(&serialize_setting(key, value)?);
        }
    }

    if source.graph.extensions != candidate.extensions {
        match (
            source.index.extensions.as_ref(),
            candidate.extensions.is_empty(),
        ) {
            (Some(span), true) => {
                edit.splice(span.0.clone(), Vec::new());
            }
            (Some(span), false) => {
                edit.splice(span.0.clone(), serialize_extensions(&candidate.extensions)?);
            }
            (None, false) => additions.push_str(&serialize_extensions(&candidate.extensions)?),
            (None, true) => {}
        }
    }

    if !additions.is_empty() {
        let insert_at = source
            .index
            .header
            .as_ref()
            .map(|span| span.0.end)
            .unwrap_or(0);
        edit.splice(insert_at..insert_at, additions);
    }
    Ok(())
}

fn replace_header_scalar(
    source: &GraphSourceDocument,
    edit: &mut GraphSourceEdit<'_>,
    key: &'static str,
    replacement: String,
) -> Result<(), GraphDocumentApplyError> {
    let span = source
        .index
        .header_values
        .get(key)
        .ok_or(GraphDocumentApplyError::MissingHeader(key))?;
    edit.splice(span.0.clone(), replacement);
    Ok(())
}

pub(super) fn splice_node_changes(
    source: &GraphSourceDocument,
    candidate: &GraphDocument,
    edit: &mut GraphSourceEdit<'_>,
) -> Result<(), GraphDocumentApplyError> {
    let before = source
        .graph
        .nodes
        .iter()
        .map(|node| (node.id, node))
        .collect::<BTreeMap<_, _>>();
    let after = candidate
        .nodes
        .iter()
        .map(|node| (node.id, node))
        .collect::<BTreeMap<_, _>>();
    let mut appended = String::new();

    for (id, old_node) in &before {
        let Some(new_node) = after.get(id).copied() else {
            remove_indexed(source, edit, GraphElementId::Node(*id), "node")?;
            for port in &old_node.ports {
                remove_indexed(source, edit, GraphElementId::Port(port.id), "port")?;
            }
            continue;
        };

        if !node_base_equal(old_node, new_node) {
            let span =
                source
                    .index
                    .nodes
                    .get(id)
                    .ok_or_else(|| GraphDocumentApplyError::MissingSpan {
                        kind: "node",
                        id: id.to_string(),
                    })?;
            edit.splice(span.0.clone(), serialize_node_base(new_node)?);
        }

        let old_ports = old_node
            .ports
            .iter()
            .map(|port| (port.id, port))
            .collect::<BTreeMap<_, _>>();
        let new_ports = new_node
            .ports
            .iter()
            .map(|port| (port.id, port))
            .collect::<BTreeMap<_, _>>();
        for (port_id, old_port) in &old_ports {
            match new_ports.get(port_id) {
                None => remove_indexed(source, edit, GraphElementId::Port(*port_id), "port")?,
                Some(new_port) if **new_port != **old_port => {
                    let span = source.index.ports.get(port_id).ok_or_else(|| {
                        GraphDocumentApplyError::MissingSpan {
                            kind: "port",
                            id: port_id.to_string(),
                        }
                    })?;
                    edit.splice(span.0.clone(), serialize_port(new_port)?);
                }
                Some(_) => {}
            }
        }

        let mut added_ports = String::new();
        for port in &new_node.ports {
            if !old_ports.contains_key(&port.id) {
                added_ports.push_str(&serialize_port(port)?);
            }
        }
        if !added_ports.is_empty() {
            let insert_at = old_node
                .ports
                .iter()
                .filter_map(|port| source.index.ports.get(&port.id))
                .map(|span| span.0.end)
                .max()
                .or_else(|| source.index.nodes.get(id).map(|span| span.0.end))
                .ok_or_else(|| GraphDocumentApplyError::MissingSpan {
                    kind: "node",
                    id: id.to_string(),
                })?;
            edit.splice(insert_at..insert_at, added_ports);
        }
    }

    for node in &candidate.nodes {
        if !before.contains_key(&node.id) {
            appended.push_str(&serialize_node(node)?);
        }
    }
    append_once(edit, appended);
    Ok(())
}

pub(super) fn splice_edge_changes(
    source: &GraphSourceDocument,
    candidate: &GraphDocument,
    edit: &mut GraphSourceEdit<'_>,
) -> Result<(), GraphDocumentApplyError> {
    let before = source
        .graph
        .edges
        .iter()
        .map(|edge| (edge.id, edge))
        .collect::<BTreeMap<_, _>>();
    let after = candidate
        .edges
        .iter()
        .map(|edge| (edge.id, edge))
        .collect::<BTreeMap<_, _>>();
    let mut appended = String::new();
    for (id, old) in &before {
        match after.get(id) {
            None => remove_indexed(source, edit, GraphElementId::Edge(*id), "edge")?,
            Some(new) if **new != **old => {
                let span = source.index.edges.get(id).ok_or_else(|| {
                    GraphDocumentApplyError::MissingSpan {
                        kind: "edge",
                        id: id.to_string(),
                    }
                })?;
                edit.splice(span.0.clone(), serialize_edge(new)?);
            }
            Some(_) => {}
        }
    }
    for edge in &candidate.edges {
        if !before.contains_key(&edge.id) {
            appended.push_str(&serialize_edge(edge)?);
        }
    }
    append_once(edit, appended);
    Ok(())
}

pub(super) fn splice_variable_changes(
    source: &GraphSourceDocument,
    candidate: &GraphDocument,
    edit: &mut GraphSourceEdit<'_>,
) -> Result<(), GraphDocumentApplyError> {
    let before = source
        .graph
        .variables
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    let after = candidate
        .variables
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    let mut appended = String::new();
    for (id, old) in &before {
        match after.get(id) {
            None => remove_indexed(source, edit, GraphElementId::Variable(*id), "variable")?,
            Some(new) if **new != **old => {
                let span = source.index.variables.get(id).ok_or_else(|| {
                    GraphDocumentApplyError::MissingSpan {
                        kind: "variable",
                        id: id.to_string(),
                    }
                })?;
                edit.splice(span.0.clone(), serialize_variable(new)?);
            }
            Some(_) => {}
        }
    }
    for variable in &candidate.variables {
        if !before.contains_key(&variable.id) {
            appended.push_str(&serialize_variable(variable)?);
        }
    }
    append_once(edit, appended);
    Ok(())
}

pub(super) fn splice_group_changes(
    source: &GraphSourceDocument,
    candidate: &GraphDocument,
    edit: &mut GraphSourceEdit<'_>,
) -> Result<(), GraphDocumentApplyError> {
    let before = source
        .graph
        .groups
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    let after = candidate
        .groups
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    let mut appended = String::new();
    for (id, old) in &before {
        match after.get(id) {
            None => remove_indexed(source, edit, GraphElementId::Group(*id), "group")?,
            Some(new) if **new != **old => {
                let span = source.index.groups.get(id).ok_or_else(|| {
                    GraphDocumentApplyError::MissingSpan {
                        kind: "group",
                        id: id.to_string(),
                    }
                })?;
                edit.splice(span.0.clone(), serialize_group(new)?);
            }
            Some(_) => {}
        }
    }
    for group in &candidate.groups {
        if !before.contains_key(&group.id) {
            appended.push_str(&serialize_group(group)?);
        }
    }
    append_once(edit, appended);
    Ok(())
}

pub(super) fn splice_note_changes(
    source: &GraphSourceDocument,
    candidate: &GraphDocument,
    edit: &mut GraphSourceEdit<'_>,
) -> Result<(), GraphDocumentApplyError> {
    let before = source
        .graph
        .notes
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    let after = candidate
        .notes
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    let mut appended = String::new();
    for (id, old) in &before {
        match after.get(id) {
            None => remove_indexed(source, edit, GraphElementId::Note(*id), "note")?,
            Some(new) if **new != **old => {
                let span = source.index.notes.get(id).ok_or_else(|| {
                    GraphDocumentApplyError::MissingSpan {
                        kind: "note",
                        id: id.to_string(),
                    }
                })?;
                edit.splice(span.0.clone(), serialize_note(new)?);
            }
            Some(_) => {}
        }
    }
    for note in &candidate.notes {
        if !before.contains_key(&note.id) {
            appended.push_str(&serialize_note(note)?);
        }
    }
    append_once(edit, appended);
    Ok(())
}

fn remove_indexed(
    source: &GraphSourceDocument,
    edit: &mut GraphSourceEdit<'_>,
    element: GraphElementId,
    kind: &'static str,
) -> Result<(), GraphDocumentApplyError> {
    let span =
        source
            .index
            .element(element)
            .ok_or_else(|| GraphDocumentApplyError::MissingSpan {
                kind,
                id: element.uuid().to_string(),
            })?;
    edit.splice(span.0.clone(), Vec::new());
    Ok(())
}

fn append_once(edit: &mut GraphSourceEdit<'_>, appended: String) {
    if !appended.is_empty() {
        let end = edit.source.original.len();
        if let Some(existing) = edit
            .splices
            .iter_mut()
            .find(|splice| splice.range == (end..end))
        {
            existing.replacement.extend(appended.into_bytes());
        } else {
            edit.append_block(appended);
        }
    }
}

fn node_base_equal(left: &GraphNode, right: &GraphNode) -> bool {
    left.id == right.id
        && left.kind == right.kind
        && left.kind_version == right.kind_version
        && left.position == right.position
        && left.authored_size == right.authored_size
        && left.parent == right.parent
        && left.order == right.order
        && left.properties == right.properties
        && left.extensions == right.extensions
}

#[derive(Serialize)]
struct NodeBaseEnvelope {
    nodes: Vec<NodeBase>,
}

#[derive(Serialize)]
struct NodeBase {
    id: NodeId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    kind: DescriptorRef,
    kind_version: u32,
    position: [f32; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    authored_size: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<NodeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    order: Option<i32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    properties: PropertyMap,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    extensions: OpaqueTable,
}

#[derive(Serialize)]
struct NodeEnvelope {
    nodes: Vec<GraphNode>,
}

#[derive(Serialize)]
struct PortEnvelope {
    nodes: Vec<PortNode>,
}

#[derive(Serialize)]
struct PortNode {
    ports: Vec<GraphPort>,
}

#[derive(Serialize)]
struct EdgeEnvelope {
    edges: Vec<GraphEdge>,
}

#[derive(Serialize)]
struct VariableEnvelope {
    variables: Vec<GraphVariable>,
}

#[derive(Serialize)]
struct GroupEnvelope {
    groups: Vec<GraphGroup>,
}

#[derive(Serialize)]
struct NoteEnvelope {
    notes: Vec<GraphNote>,
}

#[derive(Serialize)]
struct SettingEnvelope {
    settings: PropertyMap,
}

#[derive(Serialize)]
struct ExtensionEnvelope {
    extensions: OpaqueTable,
}

fn serialize_node_base(node: &GraphNode) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&NodeBaseEnvelope {
        nodes: vec![NodeBase {
            id: node.id,
            kind: node.kind.clone(),
            kind_version: node.kind_version,
            position: node.position,
            authored_size: node.authored_size,
            parent: node.parent,
            order: node.order,
            properties: node.properties.clone(),
            extensions: node.extensions.clone(),
        }],
    })?)
}

fn serialize_node(node: &GraphNode) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&NodeEnvelope {
        nodes: vec![node.clone()],
    })?)
}

fn serialize_port(port: &GraphPort) -> Result<String, toml::ser::Error> {
    let encoded = toml::to_string_pretty(&PortEnvelope {
        nodes: vec![PortNode {
            ports: vec![port.clone()],
        }],
    })?;
    let start = encoded
        .find("[[nodes.ports]]")
        .expect("PortEnvelope always serializes a nodes.ports table");
    spaced(encoded[start..].to_owned())
}

fn serialize_edge(edge: &GraphEdge) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&EdgeEnvelope {
        edges: vec![edge.clone()],
    })?)
}

fn serialize_variable(variable: &GraphVariable) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&VariableEnvelope {
        variables: vec![variable.clone()],
    })?)
}

fn serialize_group(group: &GraphGroup) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&GroupEnvelope {
        groups: vec![group.clone()],
    })?)
}

fn serialize_note(note: &GraphNote) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&NoteEnvelope {
        notes: vec![note.clone()],
    })?)
}

fn serialize_setting(
    key: &acacia_api_desc::DescriptorKey,
    value: &crate::GraphValue,
) -> Result<String, toml::ser::Error> {
    let mut settings = PropertyMap::new();
    settings.insert(key.clone(), value.clone());
    spaced(toml::to_string_pretty(&SettingEnvelope { settings })?)
}

fn serialize_extensions(extensions: &OpaqueTable) -> Result<String, toml::ser::Error> {
    spaced(toml::to_string_pretty(&ExtensionEnvelope {
        extensions: extensions.clone(),
    })?)
}

fn spaced(mut encoded: String) -> Result<String, toml::ser::Error> {
    while encoded.ends_with('\n') {
        encoded.pop();
    }
    encoded.push_str("\n\n");
    Ok(encoded)
}
