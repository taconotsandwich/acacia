use std::path::Path;

use acacia_asset::AssetRegistryError;
use acacia_graph::{
    GraphAuxiliaryOutput, GraphCompileOutput, GraphDocument, GraphSourceDocument, GraphValue,
    PortCapacity, PortDirection, VariableScope,
};
use acacia_graph_view_build::{
    encode_graph_view_asset, GraphViewDescriptorSnapshot, GraphViewEdgeId, GraphViewEdgeSnapshot,
    GraphViewEndpointSnapshot, GraphViewGraphId, GraphViewGroupId, GraphViewGroupSnapshot,
    GraphViewNodeId, GraphViewNodeSnapshot, GraphViewNoteId, GraphViewNoteSnapshot,
    GraphViewPortCapacity, GraphViewPortDirection, GraphViewPortId, GraphViewPortSnapshot,
    GraphViewSnapshot, GraphViewVariableId, GraphViewVariableScope, GraphViewVariableSnapshot,
};

use acacia_core::Asset;
use acacia_graph_view_build::GraphViewAsset;

use super::GRAPH_VIEW_OUTPUT_NAME;

pub(super) fn append_graph_view_output(
    source: &GraphSourceDocument,
    source_path: &str,
    output: &mut GraphCompileOutput,
) -> Result<(), AssetRegistryError> {
    let title = Path::new(source_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Graph")
        .to_owned();
    let snapshot = graph_view_snapshot(source.graph(), title);
    let bytes = encode_graph_view_asset(&snapshot).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to bake immutable GraphView for '{source_path}': {error}"
        ))
    })?;
    output.auxiliary_outputs.push(GraphAuxiliaryOutput {
        name: GRAPH_VIEW_OUTPUT_NAME.to_owned(),
        type_name: GraphViewAsset::TYPE_NAME.to_owned(),
        bytes,
    });
    Ok(())
}

fn graph_view_snapshot(graph: &GraphDocument, title: String) -> GraphViewSnapshot {
    GraphViewSnapshot {
        graph_id: GraphViewGraphId::from_uuid(graph.id.uuid()),
        domain: graph_view_descriptor(graph.domain.key.as_str()),
        domain_version: graph.domain_version,
        title,
        nodes: graph
            .nodes
            .iter()
            .map(|node| GraphViewNodeSnapshot {
                id: GraphViewNodeId::from_uuid(node.id.uuid()),
                descriptor: graph_view_descriptor(node.kind.key.as_str()),
                category: graph_view_category(node.kind.key.as_str()),
                icon: None,
                summary: None,
                position: node.position,
                size: node.authored_size.unwrap_or_else(|| {
                    let input_count = node
                        .ports
                        .iter()
                        .filter(|port| port.direction == PortDirection::Input)
                        .count();
                    let output_count = node
                        .ports
                        .iter()
                        .filter(|port| port.direction == PortDirection::Output)
                        .count();
                    let port_rows = input_count.max(output_count).max(1) as f32;
                    [
                        216.0,
                        (54.0 + port_rows * 22.0 + node.properties.len() as f32 * 30.0).max(74.0),
                    ]
                }),
                parent: node
                    .parent
                    .map(|parent| GraphViewNodeId::from_uuid(parent.uuid())),
                ports: node
                    .ports
                    .iter()
                    .map(|port| GraphViewPortSnapshot {
                        id: GraphViewPortId::from_uuid(port.id.uuid()),
                        descriptor: graph_view_descriptor(port.definition.key.as_str()),
                        data_type: graph_view_descriptor(port.data_type.key.as_str()),
                        direction: match port.direction {
                            PortDirection::Input => GraphViewPortDirection::Input,
                            PortDirection::Output => GraphViewPortDirection::Output,
                        },
                        capacity: match port.capacity {
                            PortCapacity::None => GraphViewPortCapacity::None,
                            PortCapacity::Single => GraphViewPortCapacity::Single,
                            PortCapacity::Multi => GraphViewPortCapacity::Multi,
                        },
                        order: port.order,
                        value_preview: port.default_value.as_ref().map(graph_view_value_preview),
                    })
                    .collect(),
            })
            .collect(),
        edges: graph
            .edges
            .iter()
            .map(|edge| GraphViewEdgeSnapshot {
                id: GraphViewEdgeId::from_uuid(edge.id.uuid()),
                descriptor: graph_view_descriptor(edge.kind.key.as_str()),
                from: GraphViewEndpointSnapshot {
                    node: GraphViewNodeId::from_uuid(edge.from.node.uuid()),
                    port: edge
                        .from
                        .port
                        .map(|port| GraphViewPortId::from_uuid(port.uuid())),
                },
                to: GraphViewEndpointSnapshot {
                    node: GraphViewNodeId::from_uuid(edge.to.node.uuid()),
                    port: edge
                        .to
                        .port
                        .map(|port| GraphViewPortId::from_uuid(port.uuid())),
                },
                order: edge.order,
            })
            .collect(),
        variables: graph
            .variables
            .iter()
            .map(|variable| GraphViewVariableSnapshot {
                id: GraphViewVariableId::from_uuid(variable.id.uuid()),
                name: variable.name.clone(),
                data_type: graph_view_descriptor(variable.data_type.key.as_str()),
                scope: match variable.scope {
                    VariableScope::Local => GraphViewVariableScope::Local,
                    VariableScope::Input => GraphViewVariableScope::Input,
                    VariableScope::Output => GraphViewVariableScope::Output,
                },
                order: variable.order,
                value_preview: variable
                    .default_value
                    .as_ref()
                    .map(graph_view_value_preview),
            })
            .collect(),
        groups: graph
            .groups
            .iter()
            .map(|group| GraphViewGroupSnapshot {
                id: GraphViewGroupId::from_uuid(group.id.uuid()),
                title: group.title.clone(),
                bounds: group.bounds,
                members: group
                    .members
                    .iter()
                    .map(|member| GraphViewNodeId::from_uuid(member.uuid()))
                    .collect(),
            })
            .collect(),
        notes: graph
            .notes
            .iter()
            .map(|note| GraphViewNoteSnapshot {
                id: GraphViewNoteId::from_uuid(note.id.uuid()),
                title: note.title.clone(),
                text: note.text.clone(),
                position: note.position,
                size: note.size,
            })
            .collect(),
    }
}

fn graph_view_descriptor(key: &str) -> GraphViewDescriptorSnapshot {
    GraphViewDescriptorSnapshot {
        key: key.to_owned(),
        label: graph_view_label(key),
        color: None,
    }
}

fn graph_view_label(key: &str) -> String {
    let leaf = key.rsplit(['.', '/', ':']).next().unwrap_or(key);
    let mut label = String::with_capacity(leaf.len());
    let mut uppercase_next = true;
    for character in leaf.chars() {
        if matches!(character, '_' | '-') {
            if !label.ends_with(' ') && !label.is_empty() {
                label.push(' ');
            }
            uppercase_next = true;
        } else if uppercase_next {
            label.extend(character.to_uppercase());
            uppercase_next = false;
        } else {
            label.push(character);
        }
    }
    if label.is_empty() {
        key.to_owned()
    } else {
        label
    }
}

fn graph_view_category(key: &str) -> String {
    let mut parts = key.split(['.', '/', ':']).collect::<Vec<_>>();
    if parts.len() > 1 {
        parts.pop();
    }
    parts
        .last()
        .map_or_else(|| "Graph".to_owned(), |part| graph_view_label(part))
}

fn graph_view_value_preview(value: &GraphValue) -> String {
    const MAX_PREVIEW_CHARS: usize = 256;
    let value = match value {
        GraphValue::Bool(value) => value.to_string(),
        GraphValue::I64(value) => value.to_string(),
        GraphValue::U64(value) => value.to_string(),
        GraphValue::F64(value) => value.to_string(),
        GraphValue::String(value) => value.clone(),
        GraphValue::Enum(value) => value.to_string(),
        GraphValue::Flags(values) => values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        GraphValue::Vec2(value) => format!("{}, {}", value[0], value[1]),
        GraphValue::Vec3(value) => format!("{}, {}, {}", value[0], value[1], value[2]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            format!("{}, {}, {}, {}", value[0], value[1], value[2], value[3])
        }
        GraphValue::Asset(value) => value.asset.to_string(),
        GraphValue::Graph(value) => value.to_string(),
        GraphValue::Node(value) => value.to_string(),
        GraphValue::Variable(value) => value.to_string(),
        GraphValue::List(value) => format!("{} values", value.values.len()),
        GraphValue::Map(value) => format!("{} entries", value.values.len()),
        GraphValue::Opaque(_) => "opaque value".to_owned(),
    };
    let mut chars = value.chars();
    let preview = chars.by_ref().take(MAX_PREVIEW_CHARS).collect::<String>();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}
