use super::GraphSignal;
use super::GraphValue;
use super::SourceGraphDefinition;
use super::SourceGraphNodeKind;
use acacia_audio_core::GraphError;

use crate::GraphMath;
use acacia_audio_effects::DspEffect;

use acacia_audio_core::AudioClip;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use std::collections::BTreeMap;
use std::sync::Arc;

pub mod clip;
pub mod controls;
#[cfg(feature = "test-support")]
pub mod delay;
#[cfg(not(feature = "test-support"))]
mod delay;
pub mod prepare;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
mod recording;

pub use recording::GraphAssets;

#[cfg(feature = "test-support")]
pub mod render;
#[cfg(not(feature = "test-support"))]
mod render;
pub mod replacement;
pub mod replacement_control;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;
test_access! {

#[derive(Debug, Clone, Copy, PartialEq)]
// Audio edges use fixed inline frames so copying an edge never allocates.
#[allow(clippy::large_enum_variant)]
enum Sample {
    Audio([f32; acacia_audio_core::MAX_AUDIO_CHANNELS]),
    Float(f32),
    Integer(i32),
    Boolean(bool),
    Trigger(bool),
}
}

impl Sample {
    fn zero(signal: GraphSignal) -> Self {
        match signal {
            GraphSignal::Audio { .. } => Self::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]),
            GraphSignal::Float => Self::Float(0.0),
            GraphSignal::Integer => Self::Integer(0),
            GraphSignal::Boolean => Self::Boolean(false),
            GraphSignal::Trigger => Self::Trigger(false),
        }
    }
    test_access! {
        fn float(self) -> f32 {
            if let Self::Float(value) = self {
                value
            } else {
                0.0
            }
        }
    }

    fn boolean(self) -> bool {
        matches!(self, Self::Boolean(true) | Self::Trigger(true))
    }
    fn from_audio(samples: &[f32]) -> Self {
        let mut frame = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        frame[..samples.len()].copy_from_slice(samples);
        Self::Audio(frame)
    }
    fn audio(self) -> [f32; acacia_audio_core::MAX_AUDIO_CHANNELS] {
        if let Self::Audio(value) = self {
            value
        } else {
            [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]
        }
    }
}

impl From<GraphValue> for Sample {
    fn from(value: GraphValue) -> Self {
        match value {
            GraphValue::Float(value) => Self::Float(value),
            GraphValue::Integer(value) => Self::Integer(value),
            GraphValue::Boolean(value) => Self::Boolean(value),
        }
    }
}

#[derive(Debug)]
struct Node {
    inputs: DspBuffer<Option<usize>>,
    outputs: DspBuffer<usize>,
    state: NodeState,
}
test_access! {

#[derive(Debug)]
enum NodeState {
    Input(usize),
    Constant(GraphValue),
    Oscillator {
        source: acacia_audio_voice::voice::oscillator::Oscillator,
        options: acacia_audio_voice::voice::oscillator::OscillatorOptions,
    },
    Clip(Box<dyn clip::GraphClip>),
    Granular {
        source: Box<acacia_audio_voice::voice::granular::Granulator>,
        playing: bool,
    },
    Effect {
        effect: Box<dyn DspEffect>,
        channels: usize,
        bypass: bool,
    },
    Gain {
        gain: f32,
        channels: usize,
    },
    Mix {
        channels: usize,
    },
    Math(GraphMath),
    Greater,
    Select,
    Delay(delay::History),
    OnStart(bool),
    Interval {
        period: f64,
        phase: f64,
    },
    TriggerMerge,
    TriggerGate,
    SampleHold {
        value: Box<Sample>,
        _storage: MemoryReservation,
    },
    Wind(super::wind::Wind),
    Modal(Box<super::modal::Modal>),
}
}

/// All buffers and processors are constructed off the render thread. Every
/// edge carries one sample so feedback and value-rate modulation use the same
/// timing regardless of the host's callback size.
#[derive(Debug)]
pub struct GraphRenderer {
    #[cfg(feature = "test-support")]
    pub program: Arc<prepare::Program>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) program: Arc<prepare::Program>,
    pub(crate) recording_assets: Arc<GraphAssets>,
    pub(crate) id: u64,
    nodes: DspBuffer<Node>,
    order: DspBuffer<usize>,
    delays: DspBuffer<usize>,
    values: DspBuffer<Sample>,
    input_values: DspBuffer<Sample>,
    input_signals: DspBuffer<GraphSignal>,
    output: usize,
    completion: Option<usize>,
    channels: usize,
    rate: u32,
    tail_limit: u64,
    tail_remaining: Option<u64>,
    pub(crate) pending: controls::PendingControls,
    #[cfg(feature = "test-support")]
    pub control: Option<controls::GraphControl>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) control: Option<controls::GraphControl>,
    _storage: MemoryReservation,
}

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(test)]
#[path = "tests/source_graph_memory.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "tests/source_graph_program_memory.rs"]
mod program_memory_tests;

pub trait GraphRendererControlInternal {
    fn control_mut(&mut self) -> Option<&mut controls::GraphControl>;
    fn take_control(&mut self) -> Option<controls::GraphControl>;
}

pub trait GraphRendererCaptureInternal {
    fn id(&self) -> u64;
    fn set_id(&mut self, id: u64);
    fn install_replay(&mut self, replay: crate::ReplayGraphInputs);
}

impl GraphRendererCaptureInternal for GraphRenderer {
    fn id(&self) -> u64 {
        self.id
    }

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn install_replay(&mut self, replay: crate::ReplayGraphInputs) {
        self.pending.replay = Some(replay);
    }
}

impl GraphRenderer {
    pub fn id(&self) -> u64 {
        self.id
    }
}
impl GraphRendererControlInternal for GraphRenderer {
    fn control_mut(&mut self) -> Option<&mut controls::GraphControl> {
        self.control.as_mut()
    }
    fn take_control(&mut self) -> Option<controls::GraphControl> {
        self.control.take()
    }
}
