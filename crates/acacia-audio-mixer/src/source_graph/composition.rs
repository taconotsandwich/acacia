use super::definition::SourceGraphDefinition;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::GraphErrorInternal;
use std::collections::{BTreeMap, BTreeSet};

use super::GraphConnection;
use super::GraphPin;
use super::GraphSignal;
use super::GraphValue;
use super::definition::{SourceGraphNode, SourceGraphNodeKind as Kind};
use acacia_audio_core::GraphError;

/// Default values applied to named value inputs before constructing a voice.
pub type GraphPreset = BTreeMap<String, GraphValue>;

/// Pins and public input names belonging to one inserted subgraph. Outputs are
/// available for further wiring; they do not become parent outputs implicitly.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphComposition {
    pub outputs: BTreeMap<String, GraphPin>,
    pub inputs: BTreeMap<String, String>,
    pub nodes: BTreeMap<u32, u32>,
}

impl<H: ControlHost> SourceGraphDefinition<H> {
    /// Copy a definition with checked input defaults. The original definition
    /// and already prepared programs keep their previous values.
    pub fn with_preset(&self, preset: &GraphPreset) -> Result<Self, GraphError> {
        self.validate_structure()?;
        let mut graph = self.clone();
        for (name, value) in preset {
            let node = graph.nodes.iter_mut().find(
                |node| matches!(&node.kind, Kind::Input { name: input, .. } if input == name),
            );
            let Some(node) = node else {
                return Err(GraphError::new(None, Some(name), "unknown preset input"));
            };
            let Kind::Input {
                signal, default, ..
            } = &mut node.kind
            else {
                unreachable!("input node")
            };
            if value.signal() != *signal
                || matches!(value, GraphValue::Float(value) if !value.is_finite())
            {
                return Err(GraphError::new(
                    Some(node.id),
                    Some(name),
                    "preset must be finite and match the input value type",
                ));
            }
            *default = Some(*value);
        }
        Ok(graph)
    }

    /// Insert independent nodes from a reusable definition. Bound inputs read
    /// parent output pins; unbound value/trigger inputs become `namespace.name`.
    /// Audio inputs require bindings. Presets cannot also have a connection.
    /// The parent may still be under construction; validate it before preparing.
    /// Any composition error leaves the parent unchanged.
    pub fn compose(
        &mut self,
        namespace: &str,
        subgraph: &Self,
        bindings: &BTreeMap<String, GraphPin>,
        preset: &GraphPreset,
    ) -> Result<GraphComposition, GraphError> {
        let fail = |pin: Option<&str>, message| GraphError::new(None, pin, message);
        if !super::validation::valid_name(namespace) {
            return Err(fail(None, "invalid subgraph namespace"));
        }
        let child = subgraph.with_preset(preset)?;
        let layout = child.structure_layout()?;
        let mut used = BTreeSet::new();
        let mut public_names = BTreeSet::new();
        for node in &self.nodes {
            if !used.insert(node.id) {
                return Err(GraphError::new(
                    Some(node.id),
                    None,
                    "duplicate parent node ID",
                ));
            }
            if let Kind::Input { name, .. } = &node.kind {
                public_names.insert(name.clone());
            }
        }
        let mut bound = BTreeMap::new();
        for (name, source) in bindings {
            let input = layout
                .inputs
                .iter()
                .find(|input| input.name == *name)
                .ok_or_else(|| fail(Some(name), "unknown subgraph input"))?;
            if preset.contains_key(name) {
                return Err(fail(
                    Some(name),
                    "input cannot have both a preset and a connection",
                ));
            }
            let pin = self
                .nodes
                .iter()
                .find(|node| node.id == source.node)
                .and_then(|node| {
                    node.kind
                        .output_pins()
                        .into_iter()
                        .find(|pin| pin.name == source.pin)
                })
                .ok_or_else(|| {
                    GraphError::new(
                        Some(source.node),
                        Some(&source.pin),
                        "parent output does not exist",
                    )
                })?;
            if pin.signal != input.signal {
                return Err(fail(
                    Some(name),
                    "subgraph connection has a different signal type",
                ));
            }
            bound.insert(input.source.node, source.clone());
        }
        let mut result = GraphComposition {
            outputs: BTreeMap::new(),
            inputs: BTreeMap::new(),
            nodes: BTreeMap::new(),
        };
        let mut nodes = Vec::new();
        let mut next = 0u32;
        for node in &child.nodes {
            if bound.contains_key(&node.id) {
                continue;
            }
            while used.contains(&next) {
                next = next
                    .checked_add(1)
                    .ok_or_else(|| fail(None, "node IDs are exhausted"))?;
            }
            used.insert(next);
            result.nodes.insert(node.id, next);
            let mut kind = node.kind.clone();
            if let Kind::Input { name, signal, .. } = &mut kind {
                if matches!(signal, GraphSignal::Audio { .. }) {
                    return Err(fail(
                        Some(name),
                        "subgraph audio input requires a connection",
                    ));
                }
                let public = format!("{namespace}.{name}");
                if !super::validation::valid_name(&public) || !public_names.insert(public.clone()) {
                    return Err(fail(
                        Some(name),
                        "composed input name is invalid or already exists",
                    ));
                }
                result.inputs.insert(name.clone(), public.clone());
                *name = public;
            }
            nodes.push(SourceGraphNode { id: next, kind });
        }
        let source = |pin: &GraphPin| {
            bound
                .get(&pin.node)
                .cloned()
                .unwrap_or_else(|| GraphPin::new(result.nodes[&pin.node], &pin.pin))
        };
        let connections: Vec<_> = child
            .connections
            .iter()
            .map(|edge| GraphConnection {
                from: source(&edge.from),
                to: GraphPin::new(result.nodes[&edge.to.node], &edge.to.pin),
            })
            .collect();
        result.outputs = child
            .outputs
            .iter()
            .map(|output| (output.name.clone(), source(&output.source)))
            .collect();
        if self.nodes.len() + nodes.len() > super::MAX_GRAPH_NODES
            || self.connections.len() + connections.len() > super::MAX_GRAPH_CONNECTIONS
            || public_names.len() > super::MAX_GRAPH_INTERFACE_PINS
        {
            return Err(fail(
                None,
                "composed graph exceeds node, connection, or input limits",
            ));
        }
        let mut delays = 0u64;
        for node in self.nodes.iter().chain(&nodes) {
            if let Kind::Delay { signal, frames } = node.kind {
                let channels = match signal {
                    GraphSignal::Audio { channels } => channels,
                    _ => 1,
                };
                delays = delays.saturating_add(u64::from(frames) * u64::from(channels));
            }
        }
        if delays > super::MAX_GRAPH_DELAY_SAMPLES as u64 {
            return Err(fail(None, "composed graph exceeds delay storage limit"));
        }
        self.nodes.extend(nodes);
        self.connections.extend(connections);
        Ok(result)
    }
}
