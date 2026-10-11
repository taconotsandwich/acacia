use std::collections::BTreeMap;
use std::sync::Arc;

use super::{GraphLayout, SourceGraphDefinition};
use crate::{AudioClip, AudioError, AudioMemory, AudioState, PlayOptions, VoiceId};

/// Construction limits for each graph voice.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceGraphOptions {
    /// Render this many seconds after `finished` or key-off. Audible generators
    /// stop, granular voices release, and DSP/delays continue. This explicit
    /// duration also bounds feedback loops that would otherwise never finish.
    pub tail_seconds: f32,
    /// Maximum accepted controls, including future controls already read by
    /// the render thread. A full queue rejects a write without changing audio.
    pub control_capacity: u32,
}

impl Default for SourceGraphOptions {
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
pub struct SourceGraph(pub(crate) Arc<super::runtime::prepare::Program>);

impl SourceGraphDefinition {
    /// Prepare a graph for a mixer sample rate. Playback requires an `audio`
    /// output and optionally a `finished` trigger output. Without completion
    /// the graph plays until key-off or stop. Streamed clip voices cache a
    /// bounded opening before playback; later frames decode on the stream worker.
    pub fn prepare(
        &self,
        memory: &AudioMemory,
        processors: Option<&crate::processor::AudioProcessors>,
        sample_rate: u32,
        options: SourceGraphOptions,
        mut resolve: impl FnMut(&str) -> Option<Arc<AudioClip>>,
    ) -> Result<SourceGraph, AudioError> {
        let storage = super::runtime::prepare::storage::Storage::admit(self, memory)?;
        let effects =
            crate::memory::buffer::DspBuffer::try_from_fn(self.nodes.len(), memory, |index| {
                match &self.nodes[index].kind {
                    super::SourceGraphNodeKind::Effect { effect, .. } => {
                        effect.resolve_parameters(processors).map(Some)
                    }
                    _ => Ok(None),
                }
            })?;
        let mut index = 0;
        let layout = self
            .validate_layout(|node| {
                let parameters = effects[index]
                    .as_ref()
                    .map_or(&[][..], |schema| schema.descriptors());
                index += 1;
                Ok(node.kind.input_pins_with(parameters))
            })
            .map_err(AudioError::InvalidGraph)?;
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
            .map_err(AudioError::InvalidGraph)?;
        super::runtime::prepare::Program::new(
            self,
            layout,
            sample_rate,
            options,
            clips,
            effects,
            storage.retained,
        )
        .map_err(AudioError::InvalidGraph)
        .map(|program| SourceGraph(Arc::new(program)))
    }
}

impl SourceGraph {
    pub fn sample_rate(&self) -> u32 {
        self.0.rate
    }
    pub fn layout(&self) -> &GraphLayout {
        &self.0.layout
    }
    pub fn options(&self) -> SourceGraphOptions {
        self.0.options
    }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for crate::AudioClip {}
    impl Sealed for super::SourceGraph {}
    impl<T: super::AudioPlayable + ?Sized> Sealed for std::sync::Arc<T> {}
}

/// Sources accepted by `AudioState::play`.
pub trait AudioPlayable: sealed::Sealed {
    #[doc(hidden)]
    fn play_on(&self, audio: &mut AudioState, options: &PlayOptions)
    -> Result<VoiceId, AudioError>;
}

impl AudioPlayable for AudioClip {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        audio.play_source(crate::state::oscillator::StartSource::Clip(self), options)
    }
}

impl AudioPlayable for SourceGraph {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        audio.play_source(crate::state::oscillator::StartSource::Graph(self), options)
    }
}

impl<T: AudioPlayable + ?Sized> AudioPlayable for Arc<T> {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        (**self).play_on(audio, options)
    }
}
