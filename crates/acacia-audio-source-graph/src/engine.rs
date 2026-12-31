use super::AudioGraphSignal;
use super::AudioGraphValue;
use super::AudioSourceGraphDefinition;
use super::SourceGraphNodeKind;
use acacia_audio_core::GraphError;

use crate::GraphMath;
use acacia_audio_effects::AudioEffectProcessor;

use acacia_audio_core::AudioClip;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use std::collections::BTreeMap;
use std::sync::Arc;

mod authored;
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

pub use authored::SourceGraphDefinitionInternal;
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

impl Sample {
    fn zero(signal: AudioGraphSignal) -> Self {
        match signal {
            AudioGraphSignal::Audio { .. } => Self::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]),
            AudioGraphSignal::Float => Self::Float(0.0),
            AudioGraphSignal::Integer => Self::Integer(0),
            AudioGraphSignal::Boolean => Self::Boolean(false),
            AudioGraphSignal::Trigger => Self::Trigger(false),
        }
    }
    fn float(&self) -> f32 {
        if let Self::Float(value) = self { *value } else { 0.0 }
    }

    fn boolean(&self) -> bool {
        matches!(self, Self::Boolean(true) | Self::Trigger(true))
    }
    /// Copies the first channels of an audio frame into `output`; a scalar,
    /// and every channel past the frame, is silence.
    fn audio_into(&self, output: &mut [f32]) {
        let Self::Audio(frame) = self else {
            output.fill(0.0);
            return;
        };
        let channels = output.len().min(frame.len());
        output[..channels].copy_from_slice(&frame[..channels]);
        output[channels..].fill(0.0);
    }
}

impl From<AudioGraphValue> for Sample {
    fn from(value: AudioGraphValue) -> Self {
        match value {
            AudioGraphValue::Float(value) => Self::Float(value),
            AudioGraphValue::Integer(value) => Self::Integer(value),
            AudioGraphValue::Boolean(value) => Self::Boolean(value),
        }
    }
}

#[derive(Debug)]
struct Node {
    inputs: DspBuffer<Option<usize>>,
    outputs: DspBuffer<usize>,
    state: NodeState,
}
#[derive(Debug)]
enum NodeState {
    Input(usize),
    Constant(AudioGraphValue),
    Oscillator {
        source: acacia_audio_voice::voice::oscillator::Oscillator,
        options: acacia_audio_voice::voice::oscillator::AudioOscillatorOptions,
    },
    Clip {
        clip: Box<dyn clip::GraphClip>,
        channels: usize,
    },
    Granular {
        source: Box<acacia_audio_voice::voice::granular::Granulator>,
        playing: bool,
    },
    Effect {
        effect: Box<dyn AudioEffectProcessor>,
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

/// All buffers and processors are constructed off the render thread. Every
/// edge carries one sample so feedback and value-rate modulation use the same
/// timing regardless of the host's callback size. A node writes its output in
/// place and touches only the channels of its pin: an audio edge is as wide as
/// the widest layout, and moving whole frames costs more than the nodes do.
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
    input_signals: DspBuffer<AudioGraphSignal>,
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
