use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

#[cfg(feature = "test-support")]
pub mod assets;
#[cfg(not(feature = "test-support"))]
mod assets;
#[cfg(feature = "graph-authoring")]
pub mod authoring;
#[cfg(feature = "test-support")]
pub mod composition;
#[cfg(not(feature = "test-support"))]
mod composition;
pub use composition::{GraphComposition, GraphPreset};
#[cfg(feature = "test-support")]
pub mod modal;
#[cfg(not(feature = "test-support"))]
mod modal;
pub use modal::{MAX_MODAL_MODES, ModalMaterial, ModalMode, ModalOptions};
#[cfg(feature = "test-support")]
pub mod pins;
#[cfg(not(feature = "test-support"))]
mod pins;
pub mod playback;
#[cfg(feature = "test-support")]
pub mod replacement;
#[cfg(not(feature = "test-support"))]
mod replacement;
pub use replacement::GraphReplacementState;
#[doc(hidden)]
pub mod runtime;
pub use playback::{SourceGraph, SourceGraphOptions};
#[cfg(feature = "test-support")]
pub mod structure;
#[cfg(not(feature = "test-support"))]
mod structure;
#[cfg(feature = "test-support")]
pub mod validation;
#[cfg(not(feature = "test-support"))]
mod validation;
#[cfg(feature = "test-support")]
pub mod wind;
#[cfg(not(feature = "test-support"))]
mod wind;
pub use assets::SourceGraphLoader;
pub use pins::GraphNodePin;
pub use validation::{GraphError, GraphInterfacePin, GraphLayout, GraphNodeLayout};
pub use wind::WindOptions;

pub const MAX_GRAPH_NODES: usize = 512;
pub const MAX_GRAPH_CONNECTIONS: usize = 4096;
pub const MAX_GRAPH_INTERFACE_PINS: usize = 64;
pub const MAX_GRAPH_DELAY_SAMPLES: usize = 16_777_216;

/// Audio pins carry 1..=64 channels. Value pins carry one typed value per
/// sample; triggers carry at most one pulse per sample. No implicit conversions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum GraphSignal {
    Audio { channels: u16 },
    Float,
    Integer,
    Boolean,
    Trigger,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum GraphValue {
    Float(f32),
    Integer(i32),
    Boolean(bool),
}

impl GraphValue {
    pub fn signal(self) -> GraphSignal {
        match self {
            Self::Float(_) => GraphSignal::Float,
            Self::Integer(_) => GraphSignal::Integer,
            Self::Boolean(_) => GraphSignal::Boolean,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphMath {
    Add,
    Subtract,
    Multiply,
    Divide,
    Minimum,
    Maximum,
}

/// Construction-time node configuration. Pin names and types are available
/// through `input_pins` and `output_pins`; DSP parameter pins are `param_N`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceGraphNodeKind {
    Input {
        name: String,
        signal: GraphSignal,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<GraphValue>,
    },
    Constant {
        value: GraphValue,
    },
    Oscillator {
        options: crate::OscillatorOptions,
    },
    Clip {
        clip: String,
        channels: u16,
        #[serde(default)]
        looping: bool,
        #[serde(default = "enabled")]
        autoplay: bool,
    },
    Granular {
        clip: String,
        options: crate::GranularOptions,
        #[serde(default = "enabled")]
        autoplay: bool,
    },
    Effect {
        effect: crate::EffectPreset,
        channels: u16,
    },
    Gain {
        channels: u16,
        gain: f32,
    },
    Mix {
        channels: u16,
        inputs: u16,
    },
    Math {
        operation: GraphMath,
    },
    /// Emits true when a is greater than b.
    Greater,
    Select {
        signal: GraphSignal,
    },
    /// Separates graph execution into read-old-state and write-new-state phases.
    /// At least one frame is required, including for value and trigger feedback.
    Delay {
        signal: GraphSignal,
        frames: u32,
    },
    OnStart,
    /// Interval rounded to the nearest output sample, with a minimum of one.
    Interval {
        seconds: f32,
    },
    TriggerMerge {
        inputs: u16,
    },
    TriggerGate,
    SampleHold {
        initial: GraphValue,
    },
    /// Band-passed noise whose center and level follow a speed value pin.
    Wind {
        options: WindOptions,
    },
    /// A bank of decaying modes that a trigger strikes.
    Modal {
        options: ModalOptions,
    },
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceGraphNode {
    pub id: u32,
    pub kind: SourceGraphNodeKind,
}

impl<'de> Deserialize<'de> for SourceGraphNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Node {
            id: u32,
            kind: acacia_binary::Value,
        }
        let node = Node::deserialize(deserializer)?;
        let kind = acacia_binary::from_value(node.kind).map_err(|error| {
            serde::de::Error::custom(format!("source graph node {}: {error}", node.id))
        })?;
        Ok(Self { id: node.id, kind })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphPin {
    pub node: u32,
    pub pin: String,
}

impl GraphPin {
    pub fn new(node: u32, pin: impl Into<String>) -> Self {
        Self {
            node,
            pin: pin.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphConnection {
    pub from: GraphPin,
    pub to: GraphPin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphOutput {
    pub name: String,
    pub source: GraphPin,
}

/// The same representation is used by builders, TOML importers and runtime
/// binary assets. Named inputs are Input nodes; named outputs reference pins.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceGraphDefinition {
    pub nodes: Vec<SourceGraphNode>,
    #[serde(default)]
    pub connections: Vec<GraphConnection>,
    pub outputs: Vec<GraphOutput>,
}

impl Resource for SourceGraphDefinition {}
impl Asset for SourceGraphDefinition {
    const TYPE_NAME: &'static str = "acacia.audio.sourcegraph";
}

impl SourceGraphDefinition {
    pub fn node(&mut self, id: u32, kind: SourceGraphNodeKind) -> &mut Self {
        self.nodes.push(SourceGraphNode { id, kind });
        self
    }

    pub fn connect(&mut self, from: GraphPin, to: GraphPin) -> &mut Self {
        self.connections.push(GraphConnection { from, to });
        self
    }

    pub fn output(&mut self, name: impl Into<String>, source: GraphPin) -> &mut Self {
        self.outputs.push(GraphOutput {
            name: name.into(),
            source,
        });
        self
    }
}

#[cfg(test)]
#[path = "tests/source_graph.rs"]
mod tests;
