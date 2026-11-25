use super::*;
use acacia_audio_clock::ports::ControlHost;
use acacia_core::{Asset, Resource};
/// Construction-time node configuration. Pin names and types are available
/// through `input_pins` and `output_pins`; DSP parameter pins are `param_N`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
pub enum SourceGraphNodeKind<H: ControlHost> {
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
        options: acacia_audio_voice::voice::oscillator::OscillatorOptions,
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
        options: acacia_audio_voice::voice::granular::GranularOptions,
        #[serde(default = "enabled")]
        autoplay: bool,
    },
    Effect {
        effect: <H as crate::host::GraphTag>::Effect,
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
#[serde(bound = "")]
pub struct SourceGraphNode<H: ControlHost> {
    pub id: u32,
    pub kind: SourceGraphNodeKind<H>,
}

impl<'de, H: ControlHost> Deserialize<'de> for SourceGraphNode<H> {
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

/// The same representation is used by builders, TOML importers and runtime
/// binary assets. Named inputs are Input nodes; named outputs reference pins.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, bound = "")]
pub struct SourceGraphDefinition<H: ControlHost> {
    pub nodes: Vec<SourceGraphNode<H>>,
    #[serde(default)]
    pub connections: Vec<GraphConnection>,
    pub outputs: Vec<GraphOutput>,
}

impl<H: ControlHost> Resource for SourceGraphDefinition<H> {}
impl<H: ControlHost> Asset for SourceGraphDefinition<H> {
    const TYPE_NAME: &'static str = "acacia.audio.sourcegraph";
}

impl<H: ControlHost> SourceGraphDefinition<H> {
    pub fn node(&mut self, id: u32, kind: SourceGraphNodeKind<H>) -> &mut Self {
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

impl<H: ControlHost> SourceGraphDefinition<H> {
    pub(crate) fn runtime_definition(&self) -> super::SourceGraphDefinition {
        use crate::command_capture::host::Rehost;
        self.clone().rehost::<crate::host::MixerHost>()
    }
}
