#[cfg(feature = "test-support")]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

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
pub use validation::GraphInterfacePin;
pub use validation::GraphLayout;
pub use validation::GraphNodeLayout;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixerHost;

impl acacia_audio_clock::ports::ControlHost for MixerHost {
    type State = acacia_audio_clock::ports::NoState;
}

pub trait GraphTag {
    type Effect;
}

impl<H> GraphTag for H {
    type Effect = acacia_audio_voice::voice::preset::EffectPreset;
}

pub mod capture;
pub mod definition;
mod impulse_response;
pub mod preset;
pub use capture::{
    GraphInputApplication, GraphInputCapture, GraphInputDisposition, GraphInputReceipt,
    GraphInputSender, RecordedGraphInput, ReplayGraphInputs,
};
pub use preset::{DspLookup, EffectPresetDefinitionInternal, PresetParameters};
pub type SourceGraphNodeKind = definition::SourceGraphNodeKind<MixerHost>;
pub type SourceGraphNode = definition::SourceGraphNode<MixerHost>;
pub type SourceGraphDefinition = definition::SourceGraphDefinition<MixerHost>;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/source_graph.rs"]
mod tests;
