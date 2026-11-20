//! Lowers a shared-graph document onto `SourceGraphDefinition`. Node fields go
//! through the runtime's own serde form, so a new runtime field needs no new
//! lowering.

use std::collections::HashMap;

use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_graph::{
    GraphCompileContext, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge,
    GraphElementId, GraphNode, GraphPort, GraphValue, NodeId, PortDirection, PortId,
};

use super::compiler::diagnostic;
use super::keys::AudioGraphDescriptorKeys as Keys;
use crate::source_graph::{
    GraphConnection, GraphLayout, GraphOutput, GraphPin, GraphSignal, SourceGraphDefinition,
    SourceGraphNode, SourceGraphNodeKind,
};
test_access! {

/// The authored node each runtime node id came from.
pub(super) type SourceNodes = HashMap<u32, NodeId>;
}

test_access! {

pub(super) struct LoweredSourceGraph {
    pub(super) definition: SourceGraphDefinition,
    pub(super) source_nodes: SourceNodes,
}
}

type LowerResult<T> = Result<T, Box<GraphDiagnostic>>;

/// One end of an edge: a runtime node's pin, or the input of an output node.
struct PortEnd<'a> {
    port: &'a GraphPort,
    node: NodeEnd,
    pin: &'a str,
}

#[derive(Clone, Copy)]
enum NodeEnd {
    Runtime(u32),
    /// Index into the graph's output nodes.
    Output(usize),
}
test_access! {

/// `graph`'s runtime definition, or everything wrong with it.
pub(super) fn lower(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
) -> Result<LoweredSourceGraph, GraphDiagnostics> {
    let mut out = GraphDiagnostics::new();
    if let Some(variable) = graph.variables.first() {
        out.push(
            GraphDiagnostic::error(
                "audio.variables",
                "an Audio Graph takes values through input nodes, not variables",
            )
            .with_element(GraphElementId::Variable(variable.id)),
        );
    }

    let mut definition = SourceGraphDefinition::default();
    let mut source_nodes = SourceNodes::new();
    let mut output_nodes = Vec::new();
    let mut ports = HashMap::<PortId, PortEnd<'_>>::new();
    for (index, node) in graph.nodes.iter().enumerate() {
        let Some(kind) = node.kind.key.as_str().strip_prefix(Keys::NODE_PREFIX) else {
            out.push(*on_node(
                node,
                "audio.node_kind",
                format!("'{}' is not an Audio Graph node", node.kind.key),
            ));
            continue;
        };
        let end = if kind == Keys::OUTPUT_KIND {
            output_nodes.push(node);
            NodeEnd::Output(output_nodes.len() - 1)
        } else {
            let id = index as u32 + 1;
            match lower_node(node, kind, context) {
                Ok(lowered) => {
                    definition.nodes.push(SourceGraphNode { id, kind: lowered });
                    source_nodes.insert(id, node.id);
                }
                Err(diagnostic) => out.push(*diagnostic),
            }
            NodeEnd::Runtime(id)
        };
        for port in &node.ports {
            let prefix = Keys::port_prefix(kind, port.direction);
            match port.definition.key.as_str().strip_prefix(prefix.as_str()) {
                Some(pin) => {
                    ports.insert(
                        port.id,
                        PortEnd {
                            port,
                            node: end,
                            pin,
                        },
                    );
                }
                None => out.push(on_port(
                    port,
                    "audio.port_definition",
                    format!("'{}' is not a port of a {kind} node", port.definition.key),
                )),
            }
        }
    }

    let mut output_sources = vec![Vec::new(); output_nodes.len()];
    for edge in &graph.edges {
        match lower_edge(edge, &ports) {
            Ok((from, NodeEnd::Runtime(node), pin)) => {
                definition.connections.push(GraphConnection {
                    from,
                    to: GraphPin::new(node, pin),
                })
            }
            Ok((from, NodeEnd::Output(index), _)) => output_sources[index].push(from),
            Err(diagnostic) => out.push(*diagnostic),
        }
    }
    for (node, mut sources) in output_nodes.iter().copied().zip(output_sources) {
        match lower_output(node, &mut sources) {
            Ok(output) => definition.outputs.push(output),
            Err(diagnostic) => out.push(*diagnostic),
        }
    }
    if out.has_errors() {
        return Err(out);
    }
    if graph.nodes.is_empty() {
        context.push_diagnostic(GraphDiagnostic::warning(
            "audio.empty",
            "the graph has no nodes yet, so it plays silence",
        ));
        definition = silence();
    }

    match definition.structure_layout() {
        Ok(layout) => check_port_types(&ports, &layout, &mut out),
        Err(error) => out.push(diagnostic(error, &source_nodes)),
    }
    resolve_table_assets(&definition, context, &mut out);
    if out.has_errors() {
        return Err(out);
    }
    Ok(LoweredSourceGraph {
        definition,
        source_nodes,
    })
}
}

/// What a graph with no nodes plays: a source with its gain at nothing, because
/// the runtime has no silent source of its own.
fn silence() -> SourceGraphDefinition {
    let source = GraphPin::new(2, "audio");
    SourceGraphDefinition {
        nodes: vec![
            SourceGraphNode {
                id: 1,
                kind: SourceGraphNodeKind::Oscillator {
                    options: Default::default(),
                },
            },
            SourceGraphNode {
                id: 2,
                kind: SourceGraphNodeKind::Gain {
                    channels: 1,
                    gain: 0.0,
                },
            },
        ],
        connections: vec![GraphConnection {
            from: GraphPin::new(1, "audio"),
            to: source.clone(),
        }],
        outputs: vec![GraphOutput {
            name: "audio".to_string(),
            source,
        }],
    }
}

/// An asset named inside a table property arrives as plain text, so nothing
/// resolved it while lowering. The graph depends on it all the same.
fn resolve_table_assets(
    definition: &SourceGraphDefinition,
    context: &mut GraphCompileContext<'_>,
    out: &mut GraphDiagnostics,
) {
    for reference in definition.asset_references() {
        let resolved = reference
            .parse::<AssetId>()
            .map_err(|_| format!("'{reference}' is not an asset id"))
            .and_then(|asset| {
                context
                    .resolve_asset(asset, None)
                    .map_err(|error| error.to_string())
            });
        if let Err(message) = resolved {
            out.push(GraphDiagnostic::error("audio.asset", message));
        }
    }
}
test_access! {

pub(super) fn lower_node(
    node: &GraphNode,
    kind: &str,
    context: &mut GraphCompileContext<'_>,
) -> LowerResult<SourceGraphNodeKind> {
    let mut fields = Table::new();
    for (key, value) in &node.properties {
        let path = key
            .as_str()
            .strip_prefix(Keys::PROPERTY_PREFIX)
            .filter(|path| *path != "type")
            .ok_or_else(|| {
                on_node(
                    node,
                    "audio.property",
                    format!("'{key}' is not an Audio Graph property"),
                )
            })?;
        let value = lower_value(value, node, context)?;
        insert_field(&mut fields, path, value).map_err(|()| {
            on_node(
                node,
                "audio.property",
                format!("property '{path}' conflicts with another property of the node"),
            )
        })?;
    }
    if matches!(kind, "oscillator" | "granular" | "wind" | "modal") {
        // The runtime defaults every option but needs the table.
        fields
            .entry("options".to_string())
            .or_insert_with(|| Value::Table(Table::new()));
    }
    fold_signal(&mut fields);
    for field in ["default", "value", "initial"] {
        tag_scalar(&mut fields, field);
    }
    fields.insert("type".to_string(), Value::String(kind.to_string()));
    let lowered = acacia_binary::from_value(Value::Table(fields)).map_err(|error| {
        on_node(
            node,
            "audio.node_properties",
            format!("{kind} node: {error}"),
        )
    })?;
    // Internal tagging drops whatever a fieldless variant is given.
    if !node.properties.is_empty()
        && matches!(
            lowered,
            SourceGraphNodeKind::OnStart
                | SourceGraphNodeKind::Greater
                | SourceGraphNodeKind::TriggerGate
        )
    {
        return Err(on_node(
            node,
            "audio.node_properties",
            format!("{kind} node takes no properties"),
        ));
    }
    Ok(lowered)
}
}

fn lower_value(
    value: &GraphValue,
    node: &GraphNode,
    context: &mut GraphCompileContext<'_>,
) -> LowerResult<Value> {
    Ok(match value {
        GraphValue::Bool(value) => Value::Boolean(*value),
        GraphValue::I64(value) => Value::Integer(*value),
        GraphValue::U64(value) => Value::Integer(i64::try_from(*value).map_err(|_| {
            on_node(
                node,
                "audio.property_value",
                format!("{value} is out of range"),
            )
        })?),
        GraphValue::F64(value) => Value::Float(*value),
        GraphValue::String(value) => Value::String(value.clone()),
        // Enum values are descriptor keys ending in the runtime's serde name.
        GraphValue::Enum(key) => {
            let key = key.as_str();
            Value::String(key.rsplit('.').next().unwrap_or(key).to_string())
        }
        GraphValue::Asset(reference) if reference.asset == AssetId::NIL => {
            return Err(on_node(
                node,
                "audio.asset_unset",
                "choose an asset for this node",
            ));
        }
        GraphValue::Asset(reference) => {
            let asset = context
                .resolve_asset(reference.asset, reference.expected.as_ref())
                .map_err(|error| on_node(node, "audio.asset", error.to_string()))?;
            Value::String(asset.to_string())
        }
        GraphValue::List(list) => Value::Array(
            list.values
                .iter()
                .map(|value| lower_value(value, node, context))
                .collect::<LowerResult<_>>()?,
        ),
        GraphValue::Map(map) => Value::Table(
            map.values
                .iter()
                .map(|(key, value)| Ok((key.clone(), lower_value(value, node, context)?)))
                .collect::<LowerResult<_>>()?,
        ),
        // A table the author typed, in the runtime's own form.
        GraphValue::Opaque(value) => acacia_binary::to_value(value)
            .map_err(|error| on_node(node, "audio.property_value", error.to_string()))?,
        other => {
            return Err(on_node(
                node,
                "audio.property_value",
                format!("an Audio Graph property cannot hold {other:?}"),
            ));
        }
    })
}

/// Put `value` at the dotted `path` of `table`. Fails when the path runs
/// through a value that is not a table.
fn insert_field(table: &mut Table, path: &str, value: Value) -> Result<(), ()> {
    let Some((head, rest)) = path.split_once('.') else {
        table.insert(path.to_string(), value);
        return Ok(());
    };
    let inner = table
        .entry(head.to_string())
        .or_insert_with(|| Value::Table(Table::new()));
    match inner {
        Value::Table(inner) => insert_field(inner, rest, value),
        _ => Err(()),
    }
}

/// A node's `signal` and `channels` properties as the runtime's signal.
fn fold_signal(fields: &mut Table) {
    let Some(signal) = fields.remove("signal") else {
        return;
    };
    let mut table = Table::from([("type".to_string(), signal)]);
    if let Some(channels) = fields.remove("channels") {
        table.insert("channels".to_string(), channels);
    }
    fields.insert("signal".to_string(), Value::Table(table));
}

/// The scalar at `field` as the runtime's typed graph value.
fn tag_scalar(fields: &mut Table, field: &str) {
    let tag = match fields.get(field) {
        Some(Value::Float(_)) => "float",
        Some(Value::Integer(_)) => "integer",
        Some(Value::Boolean(_)) => "boolean",
        _ => return,
    };
    if let Some(value) = fields.remove(field) {
        let tagged = Table::from([
            ("type".to_string(), Value::String(tag.to_string())),
            ("value".to_string(), value),
        ]);
        fields.insert(field.to_string(), Value::Table(tagged));
    }
}

/// The source pin of `edge`, and the node end and pin it feeds.
fn lower_edge<'a>(
    edge: &GraphEdge,
    ports: &HashMap<PortId, PortEnd<'a>>,
) -> LowerResult<(GraphPin, NodeEnd, &'a str)> {
    let on_edge = |code: &str, message: String| {
        Box::new(GraphDiagnostic::error(code, message).with_element(GraphElementId::Edge(edge.id)))
    };
    let (Some(from), Some(to)) = (edge.from.port, edge.to.port) else {
        return Err(on_edge(
            "audio.edge_ports",
            "an Audio Graph edge connects two ports".to_string(),
        ));
    };
    let (Some(from), Some(to)) = (ports.get(&from), ports.get(&to)) else {
        return Err(on_edge(
            "audio.edge_ports",
            "the edge connects a port no node declares".to_string(),
        ));
    };
    if from.port.data_type != to.port.data_type {
        return Err(on_edge(
            "audio.port_type",
            format!(
                "port types '{}' and '{}' are not compatible",
                from.port.data_type.key, to.port.data_type.key
            ),
        ));
    }
    let expected = edge_kind_for(from.port.data_type.key.as_str());
    if expected != Some(edge.kind.key.as_str()) {
        return Err(on_edge(
            "audio.edge_kind",
            format!(
                "an edge of kind '{}' cannot join ports of type '{}'",
                edge.kind.key, from.port.data_type.key
            ),
        ));
    }
    let NodeEnd::Runtime(source) = from.node else {
        return Err(on_edge(
            "audio.edge_ports",
            "an output node has no output port".to_string(),
        ));
    };
    Ok((GraphPin::new(source, from.pin), to.node, to.pin))
}
test_access! {

/// The edge kind that joins ports of `data_type`.
pub(super) fn edge_kind_for(data_type: &str) -> Option<&'static str> {
    match data_type {
        Keys::TYPE_AUDIO => Some(Keys::EDGE_AUDIO),
        Keys::TYPE_FLOAT | Keys::TYPE_INTEGER | Keys::TYPE_BOOLEAN => Some(Keys::EDGE_VALUE),
        Keys::TYPE_TRIGGER => Some(Keys::EDGE_TRIGGER),
        _ => None,
    }
}
}

fn lower_output(node: &GraphNode, sources: &mut Vec<GraphPin>) -> LowerResult<GraphOutput> {
    let name = match node
        .properties
        .iter()
        .find(|(key, _)| key.as_str() == Keys::property("name"))
    {
        Some((_, GraphValue::String(name))) => name.clone(),
        _ => {
            return Err(on_node(
                node,
                "audio.output_name",
                "an output node needs a string name".to_string(),
            ));
        }
    };
    if sources.len() != 1 {
        return Err(on_node(
            node,
            "audio.output_source",
            format!(
                "output '{name}' needs exactly one source, found {}",
                sources.len()
            ),
        ));
    }
    Ok(GraphOutput {
        name,
        source: sources.remove(0),
    })
}

/// Every declared port against the pin it names: an unconnected port the node
/// does not have, or one whose type disagrees, would otherwise only surface
/// once an editor connects it.
fn check_port_types(
    ports: &HashMap<PortId, PortEnd<'_>>,
    layout: &GraphLayout,
    out: &mut GraphDiagnostics,
) {
    for end in ports.values() {
        let NodeEnd::Runtime(id) = end.node else {
            if end.pin != Keys::OUTPUT_PIN || end.port.direction != PortDirection::Input {
                out.push(on_port(
                    end.port,
                    "audio.port_definition",
                    "an output node has one input port".to_string(),
                ));
            }
            continue;
        };
        let Some(node) = layout.nodes.iter().find(|node| node.id == id) else {
            continue;
        };
        let pins = match end.port.direction {
            PortDirection::Input => &node.inputs,
            PortDirection::Output => &node.outputs,
        };
        let Some(pin) = pins.iter().find(|pin| pin.name == end.pin) else {
            // A registered effect's parameters are known only once its
            // processor is, so its unconnected parameter ports wait until then.
            if !(end.pin.starts_with("param_") && end.port.direction == PortDirection::Input) {
                out.push(on_port(
                    end.port,
                    "audio.port_unknown",
                    format!("the node has no {:?} pin '{}'", end.port.direction, end.pin),
                ));
            }
            continue;
        };
        let expected = signal_type(pin.signal);
        if end.port.data_type.key.as_str() != expected {
            out.push(on_port(
                end.port,
                "audio.port_type",
                format!(
                    "pin '{}' carries '{expected}', the port declares '{}'",
                    end.pin, end.port.data_type.key
                ),
            ));
        }
    }
}

pub(super) fn signal_type(signal: GraphSignal) -> &'static str {
    match signal {
        GraphSignal::Audio { .. } => Keys::TYPE_AUDIO,
        GraphSignal::Float => Keys::TYPE_FLOAT,
        GraphSignal::Integer => Keys::TYPE_INTEGER,
        GraphSignal::Boolean => Keys::TYPE_BOOLEAN,
        GraphSignal::Trigger => Keys::TYPE_TRIGGER,
    }
}

fn on_node(node: &GraphNode, code: &str, message: impl Into<String>) -> Box<GraphDiagnostic> {
    Box::new(GraphDiagnostic::error(code, message).with_element(GraphElementId::Node(node.id)))
}

fn on_port(port: &GraphPort, code: &str, message: String) -> GraphDiagnostic {
    GraphDiagnostic::error(code, message).with_element(GraphElementId::Port(port.id))
}
