use super::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
use crate::{AudioEffectLookup, EffectPresetDefinitionInternal};
use acacia_audio_clock::ports::ControlHost;

use std::collections::BTreeMap;
use std::sync::Arc;

use super::AudioGraphLayout;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory};

/// Construction limits for each graph voice.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioSourceGraphOptions {
    /// Render this many seconds after `finished` or key-off. Audible generators
    /// stop, granular voices release, and DSP/delays continue. This explicit
    /// duration also bounds feedback loops that would otherwise never finish.
    pub tail_seconds: f32,
    /// Maximum accepted controls, including future controls already read by
    /// the render thread. A full queue rejects a write without changing audio.
    pub control_capacity: u32,
}

impl AudioSourceGraphOptions {
    /// Replaces [`Self::tail_seconds`].
    pub fn with_tail_seconds(mut self, tail_seconds: f32) -> Self {
        self.tail_seconds = tail_seconds;
        self
    }

    /// Replaces [`Self::control_capacity`].
    pub fn with_control_capacity(mut self, control_capacity: u32) -> Self {
        self.control_capacity = control_capacity;
        self
    }
}

impl Default for AudioSourceGraphOptions {
    fn default() -> Self {
        Self {
            tail_seconds: 2.0,
            control_capacity: 256,
        }
    }
}

/// Immutable graph program and resolved assets. Each play constructs its own
/// mutable processors on the control thread. Cloning this handle shares only
/// the program and assets, never an oscillator phase, delay, or DSP instance.
#[derive(Debug, Clone)]
pub struct AudioSourceGraph(
    #[cfg(feature = "test-support")] pub Arc<super::engine::prepare::Program>,
    #[cfg(not(feature = "test-support"))] pub(crate) Arc<super::engine::prepare::Program>,
);

impl<H: ControlHost> AudioSourceGraphDefinition<H> {
    /// Prepare a graph for a mixer sample rate. Playback requires an `audio`
    /// output and optionally a `finished` trigger output. Without completion
    /// the graph plays until key-off or stop. Streamed clip voices cache a
    /// bounded opening before playback; later frames decode on the stream worker.
    pub fn prepare(
        &self,
        memory: &AudioMemory,
        processors: Option<&dyn AudioEffectLookup>,
        sample_rate: u32,
        options: AudioSourceGraphOptions,
        mut resolve: impl FnMut(&str) -> Option<Arc<AudioClip>>,
    ) -> Result<AudioSourceGraph, AudioError> {
        let storage = super::engine::prepare::storage::Storage::admit(self, memory)?;
        let effects = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(self.nodes.len(), memory, |index| {
            match &self.nodes[index].kind {
                SourceGraphNodeKind::Effect { effect, .. } => effect.resolve_parameters(processors).map(Some),
                _ => Ok(None),
            }
        })?;
        let mut index = 0;
        let layout = self
            .validate_layout(|node| {
                let parameters = effects[index].as_ref().map_or(&[][..], |schema| schema.descriptors());
                index += 1;
                Ok(node.kind.input_pins_with(parameters))
            })
            .map_err(AudioError::from)?;
        let mut clips = BTreeMap::new();
        let layout = self
            .check_assets(layout, sample_rate, |key| {
                if let Some(clip) = clips.get(key) {
                    return Some(Arc::clone(clip));
                }
                let clip = resolve(key)?;
                clips.insert(key.to_owned(), Arc::clone(&clip));
                Some(clip)
            })
            .map_err(AudioError::from)?;
        super::engine::prepare::Program::new(self, layout, sample_rate, options, clips, effects, storage.retained)
            .map_err(AudioError::from)
            .map(|program| AudioSourceGraph(Arc::new(program)))
    }
}

impl AudioSourceGraph {
    pub fn sample_rate(&self) -> u32 {
        self.0.rate
    }
    pub fn layout(&self) -> &AudioGraphLayout {
        &self.0.layout
    }
    pub fn options(&self) -> AudioSourceGraphOptions {
        self.0.options
    }
}

/// What plays a clip node, or why nothing can.
pub type PreparedClip = Result<Box<dyn super::engine::clip::GraphClip>, AudioError>;

pub trait SourceGraphInternal {
    /// A renderer of its own state over this program. `prepare_clip` answers
    /// what plays each clip node.
    fn instantiate(
        &self,
        memory: &AudioMemory,
        prepare_clip: impl FnMut(u32, &AudioClip, bool, bool) -> PreparedClip,
    ) -> Result<Box<super::engine::GraphRenderer>, AudioError>;

    fn clips(&self) -> impl Iterator<Item = &AudioClip>;
    fn has_streams(&self) -> bool;
}

impl SourceGraphInternal for AudioSourceGraph {
    fn instantiate(
        &self,
        memory: &AudioMemory,
        mut prepare_clip: impl FnMut(
            u32,
            &AudioClip,
            bool,
            bool,
        ) -> Result<Box<dyn super::engine::clip::GraphClip>, AudioError>,
    ) -> Result<Box<super::engine::GraphRenderer>, AudioError> {
        self.0.instantiate_clips(memory, &mut prepare_clip)
    }

    fn clips(&self) -> impl Iterator<Item = &AudioClip> {
        self.0.clips()
    }

    fn has_streams(&self) -> bool {
        self.0.has_streams()
    }
}
