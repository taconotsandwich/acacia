use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{DependencyGraph, DependencyGraphError};

use super::{GraphPin, GraphSignal, GraphValue, SourceGraphDefinition, SourceGraphNodeKind};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("source graph {location}: {message}")]
pub struct GraphError {
    pub node: Option<u32>,
    pub pin: Option<String>,
    pub message: String,
    location: String,
}

impl GraphError {
    pub(super) fn new(node: Option<u32>, pin: Option<&str>, message: impl Into<String>) -> Self {
        let location = match (node, pin) {
            (Some(node), Some(pin)) => format!("node {node} pin '{pin}'"),
            (Some(node), None) => format!("node {node}"),
            (None, Some(pin)) => format!("output '{pin}'"),
            (None, None) => "definition".into(),
        };
        Self {
            node,
            pin: pin.map(str::to_owned),
            message: message.into(),
            location,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphInterfacePin {
    pub name: String,
    pub signal: GraphSignal,
    pub source: GraphPin,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphNodeLayout {
    pub id: u32,
    pub inputs: Vec<super::GraphNodePin>,
    pub outputs: Vec<super::GraphNodePin>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphLayout {
    /// Node IDs in deterministic execution order. Delay outputs are read before
    /// this pass and their inputs are stored afterwards, once per sample.
    pub execution_order: Vec<u32>,
    pub inputs: Vec<GraphInterfacePin>,
    pub outputs: Vec<GraphInterfacePin>,
    pub delay_samples: usize,
    pub nodes: Vec<GraphNodeLayout>,
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 128 && !name.contains('\0')
}

fn signal_valid(signal: GraphSignal) -> bool {
    !matches!(signal, GraphSignal::Audio { channels } if !(1..=crate::MAX_AUDIO_CHANNELS as u16).contains(&channels))
}

fn value_valid(value: GraphValue) -> bool {
    !matches!(value, GraphValue::Float(value) if !value.is_finite())
}

impl SourceGraphDefinition {
    /// Validate the complete pin schema against registered processors, without
    /// loading clip assets or constructing DSP instances.
    pub fn validate(
        &self,
        processors: Option<&crate::processor::AudioProcessors>,
    ) -> Result<GraphLayout, GraphError> {
        self.validate_layout(|node| {
            node.kind
                .input_pins(processors)
                .map_err(|error| GraphError::new(Some(node.id), Some("effect"), error.to_string()))
        })
    }

    pub(super) fn validate_layout(
        &self,
        mut input_pins: impl FnMut(
            &super::SourceGraphNode,
        ) -> Result<Vec<super::GraphNodePin>, GraphError>,
    ) -> Result<GraphLayout, GraphError> {
        use SourceGraphNodeKind as Kind;
        let fail = |message| GraphError::new(None, None, message);
        if self.nodes.is_empty() || self.nodes.len() > super::MAX_GRAPH_NODES {
            return Err(fail("requires 1..=512 nodes"));
        }
        if self.connections.len() > super::MAX_GRAPH_CONNECTIONS {
            return Err(fail("at most 4096 connections are supported"));
        }
        if self.outputs.is_empty() || self.outputs.len() > super::MAX_GRAPH_INTERFACE_PINS {
            return Err(fail("requires 1..=64 named outputs"));
        }
        let mut indices = BTreeMap::new();
        let mut inputs = Vec::new();
        let mut names = BTreeSet::new();
        let mut delay_samples = 0usize;
        for (index, node) in self.nodes.iter().enumerate() {
            if indices.insert(node.id, index).is_some() {
                return Err(GraphError::new(Some(node.id), None, "duplicate node ID"));
            }
            validate_kind(node.id, &node.kind)?;
            if let Kind::Input { name, signal, .. } = &node.kind {
                if !names.insert(name) {
                    return Err(GraphError::new(
                        Some(node.id),
                        Some("name"),
                        "duplicate input name",
                    ));
                }
                inputs.push(GraphInterfacePin {
                    name: name.clone(),
                    signal: *signal,
                    source: GraphPin::new(node.id, "out"),
                });
            }
            if let Kind::Delay { signal, frames } = &node.kind {
                let channels = match signal {
                    GraphSignal::Audio { channels } => usize::from(*channels),
                    _ => 1,
                };
                let samples = usize::try_from(*frames)
                    .ok()
                    .and_then(|n| n.checked_mul(channels));
                delay_samples = samples
                    .and_then(|n| delay_samples.checked_add(n))
                    .filter(|&n| n <= super::MAX_GRAPH_DELAY_SAMPLES)
                    .ok_or_else(|| {
                        GraphError::new(
                            Some(node.id),
                            Some("frames"),
                            "graph delay storage exceeds 16777216 samples",
                        )
                    })?;
            }
        }
        if inputs.len() > super::MAX_GRAPH_INTERFACE_PINS {
            return Err(fail("at most 64 named inputs are supported"));
        }
        let input_pins: Vec<_> = self
            .nodes
            .iter()
            .map(&mut input_pins)
            .collect::<Result<_, _>>()?;
        let output_pins: Vec<_> = self
            .nodes
            .iter()
            .map(|node| node.kind.output_pins())
            .collect();
        let resolve = |reference: &GraphPin, output: bool| {
            let index = indices.get(&reference.node).copied().ok_or_else(|| {
                GraphError::new(
                    Some(reference.node),
                    Some(&reference.pin),
                    "node does not exist",
                )
            })?;
            let pins = if output {
                &output_pins[index]
            } else {
                &input_pins[index]
            };
            let signal = pins
                .iter()
                .find(|pin| pin.name == reference.pin)
                .map(|pin| pin.signal)
                .ok_or_else(|| {
                    GraphError::new(
                        Some(reference.node),
                        Some(&reference.pin),
                        if output {
                            "unknown output pin"
                        } else {
                            "unknown input pin"
                        },
                    )
                })?;
            Ok::<_, GraphError>((index, signal))
        };
        let mut connected = BTreeSet::new();
        let mut edges = Vec::new();
        for connection in &self.connections {
            let (from, from_type) = resolve(&connection.from, true)?;
            let (to, to_type) = resolve(&connection.to, false)?;
            if from_type != to_type {
                return Err(GraphError::new(
                    Some(connection.to.node),
                    Some(&connection.to.pin),
                    format!(
                        "expected {to_type:?}, received {from_type:?} from node {} pin '{}'",
                        connection.from.node, connection.from.pin
                    ),
                ));
            }
            if !connected.insert((to, connection.to.pin.as_str())) {
                return Err(GraphError::new(
                    Some(connection.to.node),
                    Some(&connection.to.pin),
                    "input has more than one connection; use a mix or merge node",
                ));
            }
            if !matches!(self.nodes[to].kind, Kind::Delay { .. }) {
                edges.push((from, to));
            }
        }
        for (index, pins) in input_pins.iter().enumerate() {
            for pin in pins {
                if pin.required && !connected.contains(&(index, pin.name.as_str())) {
                    return Err(GraphError::new(
                        Some(self.nodes[index].id),
                        Some(&pin.name),
                        "required input is not connected",
                    ));
                }
            }
        }
        let mut outputs = Vec::new();
        let mut output_names = BTreeSet::new();
        for output in &self.outputs {
            if !valid_name(&output.name) || !output_names.insert(&output.name) {
                return Err(GraphError::new(
                    None,
                    Some(&output.name),
                    "output names must be unique, nonempty UTF-8 of at most 128 bytes",
                ));
            }
            let (_, signal) = resolve(&output.source, true)?;
            outputs.push(GraphInterfacePin {
                name: output.name.clone(),
                signal,
                source: output.source.clone(),
            });
        }
        let dependencies = DependencyGraph::new(self.nodes.len(), edges)
            .map_err(|error| GraphError::new(None, None, error.to_string()))?;
        let order = dependencies.topological_order().map_err(|error| {
            let node = match &error {
                DependencyGraphError::Cycle { unresolved_nodes } => {
                    unresolved_nodes.first().map(|&index| self.nodes[index].id)
                }
                _ => None,
            };
            GraphError::new(
                node,
                None,
                "zero-delay cycle; every feedback path must pass through an explicit delay",
            )
        })?;
        Ok(GraphLayout {
            execution_order: order
                .into_iter()
                .map(|index| self.nodes[index].id)
                .collect(),
            inputs,
            outputs,
            delay_samples,
            nodes: self
                .nodes
                .iter()
                .enumerate()
                .map(|(index, node)| GraphNodeLayout {
                    id: node.id,
                    inputs: input_pins[index].clone(),
                    outputs: output_pins[index].clone(),
                })
                .collect(),
        })
    }
}

fn validate_kind(id: u32, kind: &SourceGraphNodeKind) -> Result<(), GraphError> {
    use SourceGraphNodeKind as Kind;
    let fail = |pin, message| GraphError::new(Some(id), Some(pin), message);
    match kind {
        Kind::Input {
            name,
            signal,
            default,
        } => {
            if !valid_name(name) {
                return Err(fail("name", "requires nonempty UTF-8 of at most 128 bytes"));
            }
            if !signal_valid(*signal) {
                return Err(fail("signal", "audio pins require 1..=64 channels"));
            }
            if default.is_some_and(|value| value.signal() != *signal || !value_valid(value)) {
                return Err(fail(
                    "default",
                    "default must be finite and match the input value type",
                ));
            }
        }
        Kind::Constant { value } | Kind::SampleHold { initial: value } if !value_valid(*value) => {
            return Err(fail("value", "value must be finite"));
        }
        Kind::Oscillator { options }
            if !options.frequency.is_finite() || options.frequency <= 0.0 =>
        {
            return Err(fail("frequency", "frequency must be finite and positive"));
        }
        Kind::Clip { clip, .. } | Kind::Granular { clip, .. }
            if clip.trim().is_empty() || clip.len() > 4096 || clip.contains('\0') =>
        {
            return Err(fail("clip", "invalid clip asset reference"));
        }
        Kind::Granular { options, .. } => options
            .validate()
            .map_err(|error| GraphError::new(Some(id), Some("options"), error.to_string()))?,
        Kind::Effect { effect, .. } => {
            if matches!(&effect.effect, crate::EffectDefinition::BuiltIn(config) if config.sidechain().is_some())
            {
                return Err(fail(
                    "effect.sidechain",
                    "bus detector input requires a voice or bus effect chain",
                ));
            }
            effect
                .validate()
                .map_err(|error| GraphError::new(Some(id), Some("effect"), error.to_string()))?;
        }
        Kind::Gain { gain, .. } if !gain.is_finite() => {
            return Err(fail("gain", "gain must be finite"));
        }
        Kind::Delay { signal, frames } => {
            if *frames == 0 {
                return Err(fail("frames", "a delay must contain at least one frame"));
            }
            if !signal_valid(*signal) {
                return Err(fail("signal", "audio pins require 1..=64 channels"));
            }
        }
        Kind::Select { signal } if !signal_valid(*signal) => {
            return Err(fail("signal", "audio pins require 1..=64 channels"));
        }
        Kind::Interval { seconds }
            if !seconds.is_finite() || *seconds <= 0.0 || *seconds > 3600.0 =>
        {
            return Err(fail("seconds", "interval must be finite and in (0, 3600]"));
        }
        Kind::Wind { options } => {
            if let Some((field, message)) = options.problem() {
                return Err(fail(field, message));
            }
        }
        Kind::Modal { options } => {
            if let Some((field, message)) = options.problem() {
                return Err(fail(field, message));
            }
        }
        _ => {}
    }
    match kind {
        Kind::Clip { channels, .. }
        | Kind::Effect { channels, .. }
        | Kind::Gain { channels, .. }
        | Kind::Mix { channels, .. }
            if !(1..=crate::MAX_AUDIO_CHANNELS as u16).contains(channels) =>
        {
            return Err(fail("channels", "audio pins require 1..=64 channels"));
        }
        Kind::Mix { inputs, .. } | Kind::TriggerMerge { inputs } if !(1..=64).contains(inputs) => {
            return Err(fail("inputs", "requires 1..=64 inputs"));
        }
        _ => {}
    }
    Ok(())
}
